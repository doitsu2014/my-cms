//! MCP Streamable HTTP JSON-RPC (POST /mcp), protocol versions 2025-03-26 and 2025-06-18.
//! Tool results do not depend on the negotiated version: the server is stateless, and the
//! `MCP-Protocol-Version` header is not enforced (see `docs/features/mcp.md`).
//! Test client: this crate's `tests/protocol.rs` using axum + serde_json.

use std::sync::Arc;
use std::time::Instant;

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use domain_auth::RoleDenied;
use domain_interface::{AuthenticatedActor, DomainContext};
use serde_json::{json, Value};

use crate::domain::config::McpConfig;
use crate::domain::credential::VerifyError;
use crate::domain::policy::actor_from_lookup;
use crate::handlers::{bearer, tools};
use crate::{LATEST_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS};

const MAX_TOOL_CHARS: usize = 64;
const MAX_CLIENT_CHARS: usize = 64;
const MAX_USER_AGENT_CHARS: usize = 128;

/// A parsed JSON-RPC request.
#[derive(Debug)]
pub struct RpcRequest {
    pub id: Value,
    pub method: String,
    pub body: Value,
}

pub async fn mcp_post(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<McpConfig>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let rpc = match parse_rpc(&body) {
        Ok(rpc) => rpc,
        Err(response) => return response,
    };
    let subject = match authenticate(&cfg, &ctx, &headers, &rpc.id).await {
        Ok(subject) => subject,
        Err(response) => return response,
    };
    tracing::info!(sub = %subject, method = rpc.method.as_str(), "mcp request");
    match rpc.method.as_str() {
        "initialize" => {
            log_client_info(&rpc.body);
            ok(initialize_result(&rpc.id, &rpc.body))
        }
        "notifications/initialized" => (StatusCode::ACCEPTED, Json(json!({}))).into_response(),
        _ => match authorize_actor(subject, &rpc.id).await {
            Ok(actor) => dispatch(&ctx, &actor, &rpc, &cfg, &user_agent(&headers)).await,
            Err(response) => response,
        },
    }
}

#[allow(clippy::result_large_err)] // the error is the finished response
fn parse_rpc(body: &[u8]) -> Result<RpcRequest, Response> {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(
                json!({"jsonrpc":"2.0","error":{"code":-32700,"message":"parse error"},"id":null}),
            ),
        )
            .into_response());
    };
    Ok(RpcRequest {
        id: value.get("id").cloned().unwrap_or(Value::Null),
        method: value
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        body: value,
    })
}

/// Bearer → verified subject (GoTrue JWTs are refused).
#[allow(clippy::result_large_err)] // the error is the finished response
async fn authenticate(
    cfg: &McpConfig,
    ctx: &DomainContext,
    headers: &HeaderMap,
    id: &Value,
) -> Result<String, Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = token else {
        return Err(unauthorized(cfg, id.clone(), "missing credential"));
    };
    match bearer::verify_bearer(ctx.conn.as_ref(), cfg, token).await {
        Ok(sub) => Ok(sub),
        Err(VerifyError::GoTrueJwt) => Err(unauthorized(
            cfg,
            id.clone(),
            "gotrue jwt is not an mcp credential",
        )),
        Err(_) => Err(unauthorized(cfg, id.clone(), "invalid credential")),
    }
}

/// Current CMS role for the subject (R5 exception 1: role lookup reads env per call).
#[allow(clippy::result_large_err)] // the error is the finished response
async fn authorize_actor(subject: String, id: &Value) -> Result<AuthenticatedActor, Response> {
    match domain_auth::current_roles_if_writer(&subject).await {
        Ok(roles) => Ok(actor_from_lookup(subject, roles)),
        Err(RoleDenied::Unconfigured) => Err(json_error(
            StatusCode::UNAUTHORIZED,
            id.clone(),
            "role lookup unavailable",
        )),
        Err(RoleDenied::Denied) => Err(json_error(
            StatusCode::FORBIDDEN,
            id.clone(),
            "current role denied",
        )),
    }
}

async fn dispatch(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    rpc: &RpcRequest,
    cfg: &McpConfig,
    user_agent: &str,
) -> Response {
    match rpc.method.as_str() {
        "tools/list" => ok(tools_list_result(&rpc.id)),
        "tools/call" => ok(tools_call_result(ctx, actor, rpc, cfg, user_agent).await),
        _ => json_error(StatusCode::BAD_REQUEST, rpc.id.clone(), "unknown method"),
    }
}

fn ok(body: Value) -> Response {
    (StatusCode::OK, Json(body)).into_response()
}

/// The version an `initialize` request asks for, if it is a string.
fn requested_version(body: &Value) -> Option<&str> {
    body.pointer("/params/protocolVersion")
        .and_then(Value::as_str)
}

/// Lifecycle rule of the MCP specification: echo a supported version, otherwise offer the
/// latest supported one.
fn negotiated_version(requested: Option<&str>) -> &'static str {
    SUPPORTED_PROTOCOL_VERSIONS
        .into_iter()
        .find(|supported| requested == Some(*supported))
        .unwrap_or(LATEST_PROTOCOL_VERSION)
}

fn initialize_result(id: &Value, body: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "protocolVersion": negotiated_version(requested_version(body)),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "my-cms-mcp", "version": crate::server_version() }
        }
    })
}

fn tools_list_result(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "tools": tools::catalog() }
    })
}

async fn tools_call_result(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    rpc: &RpcRequest,
    cfg: &McpConfig,
    user_agent: &str,
) -> Value {
    let name = rpc
        .body
        .pointer("/params/name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let args = rpc
        .body
        .pointer("/params/arguments")
        .cloned()
        .unwrap_or(json!({}));
    let started = Instant::now();
    let result = tools::call(
        ctx,
        actor,
        name,
        args,
        cfg.mutations_enabled,
        cfg.max_result_bytes,
    )
    .await;
    // Metadata only: never the arguments, the result text or any credential.
    tracing::info!(
        tool = %log_field(name, MAX_TOOL_CHARS),
        outcome = %outcome_of(&result),
        result_bytes = result["content"][0]["text"].as_str().map_or(0, str::len),
        duration_ms = started.elapsed().as_millis() as u64,
        user_agent = %user_agent,
        "mcp tool call"
    );
    // Assigned, not put inside `json!`: that macro would copy the whole result.
    let mut envelope = json!({"jsonrpc":"2.0","id":rpc.id});
    envelope["result"] = result;
    envelope
}

/// Cuts `s` to at most `max` characters, never inside a multibyte character.
fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((end, _)) => &s[..end],
        None => s,
    }
}

/// A client-supplied value made safe for one log line: cut, with control characters replaced.
fn log_field(s: &str, max: usize) -> String {
    truncate_chars(s, max)
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// `User-Agent` header, lossy and cut; empty when absent.
fn user_agent(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .map(|v| log_field(&String::from_utf8_lossy(v.as_bytes()), MAX_USER_AGENT_CHARS))
        .unwrap_or_default()
}

/// `ok` for a success, else the error code (text before the first `:`), `unknown` if none.
fn outcome_of(result: &Value) -> String {
    if result["isError"] == false {
        return "ok".into();
    }
    let text = result["content"][0]["text"].as_str().unwrap_or("");
    match text.split_once(':') {
        Some((code, _)) if !code.is_empty() => log_field(code, MAX_TOOL_CHARS),
        _ => "unknown".into(),
    }
}

/// Logs the client name, client version and requested protocol version an `initialize` request announces.
fn log_client_info(body: &Value) {
    let field = |key: &str| {
        body.pointer(&format!("/params/clientInfo/{key}"))
            .and_then(Value::as_str)
            .map(|v| log_field(v, MAX_CLIENT_CHARS))
            .unwrap_or_default()
    };
    tracing::info!(
        client_name = %field("name"),
        client_version = %field("version"),
        protocol_version = %log_field(requested_version(body).unwrap_or_default(), MAX_CLIENT_CHARS),
        "mcp client"
    );
}

fn unauthorized(cfg: &McpConfig, id: Value, message: &str) -> Response {
    let meta = &cfg.oauth.resource_metadata_url;
    let scope = domain_auth::oauth::SCOPE_MCP_READ;
    let www = format!("Bearer realm=\"mcp\", resource_metadata=\"{meta}\", scope=\"{scope}\"");
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, www)],
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": message }
        })),
    )
        .into_response()
}

fn json_error(status: StatusCode, id: Value, message: &str) -> Response {
    (
        status,
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": message }
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_chars_cuts_on_a_char_boundary() {
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(
            truncate_chars("xin chào \u{1F680}\u{1F680}", 9),
            "xin chào "
        );
        assert_eq!(truncate_chars("\u{1F680}\u{1F680}", 1), "\u{1F680}");
        assert_eq!(truncate_chars("", 5), "");
    }

    #[test]
    fn log_field_replaces_control_characters() {
        assert_eq!(log_field("a\nb\u{1b}c", 10), "a?b?c");
    }

    #[test]
    fn negotiated_version_echoes_supported_and_offers_the_latest() {
        for supported in ["2025-03-26", "2025-06-18"] {
            assert_eq!(negotiated_version(Some(supported)), supported);
        }
        for other in [None, Some(""), Some("2024-11-05"), Some("2025-11-25")] {
            assert_eq!(negotiated_version(other), "2025-06-18", "{other:?}");
        }
    }

    #[test]
    fn outcome_of_reads_the_error_code() {
        let ok = json!({"content":[{"type":"text","text":"{}"}],"isError":false});
        assert_eq!(outcome_of(&ok), "ok");
        let err = json!({"content":[{"type":"text","text":"NOT_FOUND: post x not found"}],"isError":true});
        assert_eq!(outcome_of(&err), "NOT_FOUND");
        let odd = json!({"content":[{"type":"text","text":"no colon here"}],"isError":true});
        assert_eq!(outcome_of(&odd), "unknown");
        assert_eq!(outcome_of(&json!({})), "unknown");
    }
}

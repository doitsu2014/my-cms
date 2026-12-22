//! MCP 2025-03-26 Streamable HTTP JSON-RPC (POST /mcp).
//! Test client: this crate's `tests/protocol.rs` using axum + serde_json.

use std::sync::Arc;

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
use crate::MCP_PROTOCOL_VERSION;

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
        "initialize" => ok(initialize_result(&rpc.id)),
        "notifications/initialized" => (StatusCode::ACCEPTED, Json(json!({}))).into_response(),
        _ => match authorize_actor(subject, &rpc.id).await {
            Ok(actor) => dispatch(&ctx, &actor, &rpc, &cfg).await,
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
) -> Response {
    match rpc.method.as_str() {
        "tools/list" => ok(tools_list_result(&rpc.id)),
        "tools/call" => ok(tools_call_result(ctx, actor, rpc, cfg).await),
        _ => json_error(StatusCode::BAD_REQUEST, rpc.id.clone(), "unknown method"),
    }
}

fn ok(body: Value) -> Response {
    (StatusCode::OK, Json(body)).into_response()
}

fn initialize_result(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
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
    let result = tools::call(
        ctx,
        actor,
        name,
        args,
        cfg.mutations_enabled,
        cfg.max_result_bytes,
    )
    .await;
    json!({"jsonrpc":"2.0","id":rpc.id,"result": result})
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

//! MCP 2025-03-26 Streamable HTTP JSON-RPC (POST /mcp).
//! Test client: this crate's `tests/protocol.rs` using axum + serde_json.

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use domain_auth::current_roles::CurrentRoleLookup;
use domain_interface::DomainContext;
use serde_json::{json, Value};

use crate::{
    auth::{actor_from_lookup, mutations_allowed},
    credentials::{hmac_key_from_env, VerifyError},
    oauth_bearer,
    tools,
    MCP_PROTOCOL_VERSION,
};

pub fn resource_metadata_url() -> String {
    let issuer = std::env::var("OAUTH_ISSUER")
        .unwrap_or_else(|_| "http://127.0.0.1:8989".to_string())
        .trim_end_matches('/')
        .to_string();
    format!("{issuer}/.well-known/oauth-protected-resource/mcp")
}

pub async fn mcp_post(
    State(ctx): State<DomainContext>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"jsonrpc":"2.0","error":{"code":-32700,"message":"parse error"},"id":null})),
            )
                .into_response();
        }
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    let method = value.get("method").and_then(Value::as_str).unwrap_or("");

    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = auth else {
        return unauthorized(id, "missing credential");
    };

    let hmac_key = match hmac_key_from_env() {
        Ok(k) => k,
        Err(_) => {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, id, "server misconfigured")
                .into_response()
        }
    };
    let subject = match oauth_bearer::verify_bearer(ctx.conn.as_ref(), &hmac_key, token).await {
        Ok(sub) => sub,
        Err(VerifyError::GoTrueJwt) => {
            return unauthorized(id, "gotrue jwt is not an mcp credential");
        }
        Err(_) => return unauthorized(id, "invalid credential"),
    };

    tracing::info!(sub = %subject, method = method, "mcp request");

    if method == "initialize" {
        return (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "my-cms-mcp", "version": env!("CARGO_PKG_VERSION") }
                }
            })),
        )
            .into_response();
    }

    if method == "notifications/initialized" {
        return (StatusCode::ACCEPTED, Json(json!({}))).into_response();
    }

    let Some(lookup) = CurrentRoleLookup::from_env() else {
        return json_error(StatusCode::UNAUTHORIZED, id, "role lookup unavailable").into_response();
    };
    let Some(roles) = lookup.roles(&subject).await else {
        return json_error(StatusCode::FORBIDDEN, id, "current role denied").into_response();
    };
    let actor = actor_from_lookup(subject, roles);

    let allow_mutations = mutations_allowed();

    match method {
        "tools/list" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools::catalog() }
            })),
        )
            .into_response(),
        "tools/call" => {
            let name = value
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let args = value
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or(json!({}));
            let result = tools::call(&ctx, &actor, name, args, allow_mutations).await;
            (
                StatusCode::OK,
                Json(json!({"jsonrpc":"2.0","id":id,"result": result})),
            )
                .into_response()
        }
        _ => json_error(StatusCode::BAD_REQUEST, id, "unknown method").into_response(),
    }
}

fn unauthorized(id: Value, message: &str) -> axum::response::Response {
    let meta = resource_metadata_url();
    let www = format!("Bearer realm=\"mcp\", resource_metadata=\"{meta}\"");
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

fn json_error(status: StatusCode, id: Value, message: &str) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": message }
        })),
    )
}

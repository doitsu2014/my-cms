//! MCP 2025-03-26 Streamable HTTP JSON-RPC (POST /mcp).
//! Test client: this crate's `tests/protocol.rs` using axum + serde_json.

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use domain_interface::DomainContext;
use serde_json::{json, Value};

use crate::{
    auth::{actor_from_lookup, lookup_from_env, mcp_audience, mutations_allowed},
    credentials::{hmac_key_from_env, verify, VerifyError},
    tools,
    MCP_PROTOCOL_VERSION,
};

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
            );
        }
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    let method = value.get("method").and_then(Value::as_str).unwrap_or("");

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
        );
    }

    if method == "notifications/initialized" {
        return (StatusCode::ACCEPTED, Json(json!({})));
    }

    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = auth else {
        return json_error(StatusCode::UNAUTHORIZED, id, "missing credential");
    };

    let hmac_key = match hmac_key_from_env() {
        Ok(k) => k,
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, id, "server misconfigured"),
    };
    let audience = mcp_audience();
    let subject = match verify(ctx.conn.as_ref(), &hmac_key, token, &audience).await {
        Ok(sub) => sub,
        Err(VerifyError::GoTrueJwt) => {
            return json_error(StatusCode::UNAUTHORIZED, id, "gotrue jwt is not an mcp credential")
        }
        Err(_) => return json_error(StatusCode::UNAUTHORIZED, id, "invalid credential"),
    };

    let Some(lookup) = lookup_from_env() else {
        return json_error(StatusCode::UNAUTHORIZED, id, "role lookup unavailable");
    };
    let Some(roles) = lookup.roles(&subject).await else {
        return json_error(StatusCode::FORBIDDEN, id, "current role denied");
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
        ),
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
        }
        _ => json_error(StatusCode::BAD_REQUEST, id, "unknown method"),
    }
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

use axum::{http::StatusCode, Json};
use serde_json::{json, Value};

use super::{mcp_resource_url, oauth_issuer};

pub async fn authorization_server() -> Result<Json<Value>, StatusCode> {
    let issuer = oauth_issuer().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "registration_endpoint": format!("{issuer}/oauth/register"),
        "revocation_endpoint": format!("{issuer}/oauth/revoke"),
        "code_challenge_methods_supported": ["S256"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "response_types_supported": ["code"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": [super::SCOPE_MCP_READ],
    })))
}

pub async fn protected_resource() -> Result<Json<Value>, StatusCode> {
    let issuer = oauth_issuer().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "resource": mcp_resource_url(),
        "authorization_servers": [issuer],
    })))
}

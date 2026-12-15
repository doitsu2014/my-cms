use std::sync::Arc;

use axum::{Extension, Json};
use serde_json::{json, Value};

use crate::domain::config::{OAuthConfig, SCOPE_MCP_READ};

pub async fn authorization_server(Extension(cfg): Extension<Arc<OAuthConfig>>) -> Json<Value> {
    let issuer = &cfg.issuer;
    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "registration_endpoint": format!("{issuer}/oauth/register"),
        "revocation_endpoint": format!("{issuer}/oauth/revoke"),
        "code_challenge_methods_supported": ["S256"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "response_types_supported": ["code"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": [SCOPE_MCP_READ],
    }))
}

pub async fn protected_resource(Extension(cfg): Extension<Arc<OAuthConfig>>) -> Json<Value> {
    Json(json!({
        "resource": cfg.resource_url,
        "authorization_servers": [cfg.issuer],
        "scopes_supported": [SCOPE_MCP_READ],
    }))
}

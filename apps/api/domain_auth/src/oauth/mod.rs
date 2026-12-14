//! CMS authorization server (MCP Authorization 2025-06-18).

pub mod authorize;
pub mod metadata;
pub mod migrations;
pub mod rate_limit;
pub mod register;
pub mod revoke;
pub mod store;
pub mod token;

use axum::{
    routing::{get, post},
    Router,
};
use domain_interface::{DomainContext, Mount, RouteRegistration};

pub const SCOPE_MCP_READ: &str = "mcp:read";
pub const CODE_TTL_SECS: i64 = 600;
pub const ACCESS_TTL_SECS: i64 = 3600;
pub const REFRESH_TTL_SECS: i64 = 8 * 3600;

pub fn mcp_resource_url() -> String {
    std::env::var("MCP_RESOURCE_URL").unwrap_or_else(|_| "http://127.0.0.1:8989/mcp".to_string())
}

pub fn oauth_issuer() -> Result<String, &'static str> {
    std::env::var("OAUTH_ISSUER")
        .map(|s| s.trim_end_matches('/').to_string())
        .map_err(|_| "missing OAUTH_ISSUER")
}

pub fn registrations(_ctx: &DomainContext) -> Vec<RouteRegistration> {
    vec![RouteRegistration {
        mount: Mount::Public,
        router: Router::new()
            .route(
                "/.well-known/oauth-authorization-server",
                get(metadata::authorization_server),
            )
            .route(
                "/.well-known/oauth-protected-resource/mcp",
                get(metadata::protected_resource),
            )
            .route("/oauth/register", post(register::register_client))
            .route(
                "/oauth/authorize",
                get(authorize::authorize_get).post(authorize::authorize_post),
            )
            .route("/oauth/token", post(token::token))
            .route("/oauth/revoke", post(revoke::revoke)),
        prefix: "/oauth",
    }]
}

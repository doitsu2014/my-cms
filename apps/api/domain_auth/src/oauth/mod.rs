//! CMS authorization server (MCP Authorization 2025-06-18).
#![deny(clippy::too_many_lines)]

pub mod authorize;
pub mod config;
pub mod consent_page;
pub mod error;
pub mod metadata;
pub mod migrations;
pub mod rate_limit;
pub mod register;
pub mod revoke;
pub mod session;
pub mod store;
pub mod token;

use std::sync::Arc;

use axum::routing::get;
use axum::routing::post;
use axum::{middleware, Extension, Router};
use domain_interface::{DomainContext, Mount, RouteRegistration};

pub use config::{OAuthConfig, OAuthConfigError};
pub use error::OAuthError;

pub const SCOPE_MCP_READ: &str = "mcp:read";
pub const CODE_TTL_SECS: i64 = 600;
pub const ACCESS_TTL_SECS: i64 = 3600;
pub const REFRESH_TTL_SECS: i64 = 8 * 3600;

fn routes() -> Router<DomainContext> {
    Router::new()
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
        .route("/oauth/revoke", post(revoke::revoke))
        .route("/oauth/session", post(session::create_session))
}

/// Attach the configuration snapshot, or answer 503 on every route when it cannot be
/// built (the gateway's `validate_config` refuses to start before this happens).
fn with_config(router: Router<DomainContext>) -> Router<DomainContext> {
    match OAuthConfig::from_env() {
        Ok(cfg) => {
            let limiter = Arc::new(rate_limit::RateLimiter::new(cfg.rate_limit_per_minute));
            router
                .layer(Extension(limiter))
                .layer(Extension(Arc::new(cfg)))
        }
        Err(e) => {
            tracing::error!(error = %e, "oauth configuration invalid; OAuth routes answer 503");
            router.layer(middleware::from_fn(
                |_req: axum::extract::Request, _next: middleware::Next| async {
                    error::unavailable()
                },
            ))
        }
    }
}

pub fn registrations(_ctx: &DomainContext) -> Vec<RouteRegistration> {
    vec![RouteRegistration {
        mount: Mount::Public,
        router: with_config(routes()),
        prefix: "/oauth",
    }]
}

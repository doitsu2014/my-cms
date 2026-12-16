//! CMS authorization server HTTP surface (MCP Authorization 2025-06-18).
#![deny(clippy::too_many_lines)]

pub mod authorize;
pub mod consent_page;
pub mod error;
pub mod grants;
pub mod me;
pub mod metadata;
pub mod rate_limit;
pub mod register;
pub mod revoke;
pub mod session;
pub mod token;

use std::sync::Arc;

use axum::routing::post;
use axum::routing::{delete, get, put};
use axum::{middleware, Extension, Router};
use domain_interface::{DomainContext, Mount, RouteRegistration};

use axum::http::{header, HeaderValue, Method};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::domain::config::{OAuthConfig, OAuthConfigError};

/// Cross-origin access to the token and revocation endpoints for a web admin on another
/// origin than the issuer (R26): exactly that origin, POST, `Content-Type`, no credentials.
/// Same-origin deployments get no CORS headers at all.
fn cors(cfg: &OAuthConfig) -> Option<CorsLayer> {
    if cfg.web_origin == cfg.issuer_origin {
        return None;
    }
    let origin = HeaderValue::from_str(&cfg.web_origin).ok()?;
    Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list([origin]))
            .allow_methods([Method::POST])
            .allow_headers([header::CONTENT_TYPE]),
    )
}

fn routes(cfg: Option<&OAuthConfig>) -> Router<DomainContext> {
    let cors = cfg.and_then(cors);
    let (token, revoke) = match cors {
        Some(cors) => (
            post(token::token).layer(cors.clone()),
            post(revoke::revoke).layer(cors),
        ),
        None => (post(token::token), post(revoke::revoke)),
    };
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
        .route("/oauth/token", token)
        .route("/oauth/revoke", revoke)
        .route("/oauth/session", post(session::create_session))
}

/// Routes behind the gateway's auth layer: the caller is an `AuthenticatedActor`.
fn protected_routes() -> Router<DomainContext> {
    Router::new()
        .route("/oauth/grants", get(grants::list_grants))
        .route("/oauth/grants/{client_id}", delete(grants::revoke_grant))
        .route("/oauth/me", get(me::me))
}

/// Administrator-only routes (the gateway's administrator mount checks the role).
fn administrator_routes() -> Router<DomainContext> {
    Router::new().route(
        "/oauth/clients/{client_id}/verified",
        put(grants::verify_client).delete(grants::unverify_client),
    )
}

/// Attach the configuration snapshot, or answer 503 on every route when it cannot be
/// built (the gateway's `validate_config` refuses to start before this happens).
fn with_config(
    router: Router<DomainContext>,
    cfg: &Result<Arc<OAuthConfig>, OAuthConfigError>,
) -> Router<DomainContext> {
    match cfg {
        Ok(cfg) => {
            let limiter = Arc::new(rate_limit::RateLimiter::new(cfg.rate_limit_per_minute));
            router
                .layer(Extension(limiter))
                .layer(Extension(cfg.clone()))
        }
        Err(_) => router.layer(middleware::from_fn(
            |_req: axum::extract::Request, _next: middleware::Next| async { error::unavailable() },
        )),
    }
}

pub fn registrations(_ctx: &DomainContext) -> Vec<RouteRegistration> {
    let cfg = OAuthConfig::from_env().map(Arc::new);
    if let Err(e) = &cfg {
        tracing::error!(error = %e, "oauth configuration invalid; OAuth routes answer 503");
    }
    vec![
        RouteRegistration {
            mount: Mount::Public,
            router: with_config(routes(cfg.as_deref().ok()), &cfg),
            prefix: "/oauth",
        },
        RouteRegistration {
            mount: Mount::Protected,
            router: with_config(protected_routes(), &cfg),
            prefix: "/oauth",
        },
        RouteRegistration {
            mount: Mount::Administrator,
            router: with_config(administrator_routes(), &cfg),
            prefix: "/oauth",
        },
    ]
}

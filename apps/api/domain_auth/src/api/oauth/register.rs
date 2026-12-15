//! `POST /oauth/register` adapter.

use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, http::StatusCode, Extension, Json};
use domain_interface::DomainContext;
use serde_json::{json, Value};

use crate::domain::config::OAuthConfig;
use crate::domain::error::OAuthError;
use crate::handlers::oauth::register::{register, RegisterBody};

use super::rate_limit::{ClientAddr, RateLimiter};

pub async fn register_client(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Extension(limiter): Extension<Arc<RateLimiter>>,
    ClientAddr(peer): ClientAddr,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> Result<(StatusCode, Json<Value>), OAuthError> {
    if !limiter.allow(&cfg, &headers, peer, "register") {
        return Err(OAuthError::TooManyRequests);
    }
    let client = register(ctx.conn.as_ref(), body).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "client_id": client.client_id,
            "token_endpoint_auth_method": "none",
            "redirect_uris": client.redirect_uris,
            "client_name": client.name,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        })),
    ))
}

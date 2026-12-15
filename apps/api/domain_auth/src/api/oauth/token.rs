//! `POST /oauth/token` adapter.

use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, Extension, Form, Json};
use domain_interface::DomainContext;
use serde_json::{json, Value};

use crate::domain::config::{OAuthConfig, ACCESS_TTL_SECS};
use crate::domain::error::OAuthError;
use crate::handlers::oauth::token::{exchange_code, rotate_refresh, IssuedTokens, TokenForm};

use super::rate_limit::{ClientAddr, RateLimiter};

pub async fn token(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Extension(limiter): Extension<Arc<RateLimiter>>,
    ClientAddr(peer): ClientAddr,
    headers: HeaderMap,
    Form(form): Form<TokenForm>,
) -> Result<Json<Value>, OAuthError> {
    if !limiter.allow(&cfg, &headers, peer, "token") {
        return Err(OAuthError::TooManyRequests);
    }
    let issued = match form.grant_type.as_deref() {
        Some("authorization_code") => exchange_code(ctx.conn.as_ref(), &cfg, &form).await,
        Some("refresh_token") => rotate_refresh(ctx.conn.as_ref(), &cfg, &form).await,
        _ => Err(OAuthError::UnsupportedGrantType),
    }?;
    Ok(token_response(issued))
}

fn token_response(issued: IssuedTokens) -> Json<Value> {
    Json(json!({
        "access_token": issued.access_token,
        "refresh_token": issued.refresh_token,
        "token_type": "Bearer",
        "expires_in": ACCESS_TTL_SECS,
        "scope": issued.scope,
    }))
}

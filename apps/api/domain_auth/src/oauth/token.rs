use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, Extension, Form, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::oauth_secrets::generate_secret;

use super::rate_limit::{ClientAddr, RateLimiter};
use super::{store, OAuthConfig, OAuthError, ACCESS_TTL_SECS, SCOPE_MCP_READ};

#[derive(Debug, Deserialize)]
pub struct TokenForm {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub code_verifier: Option<String>,
    pub resource: Option<String>,
    pub refresh_token: Option<String>,
}

fn s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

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
    match form.grant_type.as_deref() {
        Some("authorization_code") => issue_from_code(&ctx, &cfg, &form).await,
        Some("refresh_token") => rotate_refresh(&ctx, &cfg, &form).await,
        _ => Err(OAuthError::UnsupportedGrantType),
    }
}

async fn issue_from_code(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    form: &TokenForm,
) -> Result<Json<Value>, OAuthError> {
    let (Some(code), Some(verifier), Some(client_id), Some(redirect)) = (
        form.code.as_deref(),
        form.code_verifier.as_deref(),
        form.client_id.as_deref(),
        form.redirect_uri.as_deref(),
    ) else {
        return Err(OAuthError::InvalidRequest);
    };
    let resource = form.resource.as_deref().unwrap_or(&cfg.resource_url);
    if resource != cfg.resource_url {
        return Err(OAuthError::InvalidTarget);
    }
    let Ok(Some(stored)) = store::consume_code(ctx.conn.as_ref(), &cfg.key, code).await else {
        return Err(OAuthError::InvalidGrant);
    };
    if stored.client_id != client_id || stored.redirect_uri != redirect {
        return Err(OAuthError::InvalidGrant);
    }
    if stored.resource != resource {
        return Err(OAuthError::InvalidTarget);
    }
    if s256(verifier) != stored.code_challenge {
        return Err(OAuthError::InvalidGrant);
    }
    issue_pair(ctx, cfg, &stored.sub, &stored.resource, &stored.scope).await
}

async fn rotate_refresh(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    form: &TokenForm,
) -> Result<Json<Value>, OAuthError> {
    let Some(refresh) = form.refresh_token.as_deref() else {
        return Err(OAuthError::InvalidRequest);
    };
    let Ok(Some(stored)) = store::consume_refresh(ctx.conn.as_ref(), &cfg.key, refresh).await
    else {
        return Err(OAuthError::InvalidGrant);
    };
    issue_pair(ctx, cfg, &stored.sub, &stored.resource, &stored.scope).await
}

async fn issue_pair(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    sub: &str,
    resource: &str,
    scope: &str,
) -> Result<Json<Value>, OAuthError> {
    let scope = if scope.is_empty() { SCOPE_MCP_READ } else { scope };
    let access = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    let refresh = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    let access_hash =
        store::insert_access(ctx.conn.as_ref(), &cfg.key, &access, sub, resource, scope)
            .await
            .map_err(|_| OAuthError::ServerError("token: insert access"))?;
    store::insert_refresh(ctx.conn.as_ref(), &cfg.key, &refresh, access_hash, sub, resource, scope)
        .await
        .map_err(|_| OAuthError::ServerError("token: insert refresh"))?;
    tracing::info!(sub = %sub, "oauth access token issued");
    Ok(Json(json!({
        "access_token": access,
        "refresh_token": refresh,
        "token_type": "Bearer",
        "expires_in": ACCESS_TTL_SECS,
        "scope": scope,
    })))
}

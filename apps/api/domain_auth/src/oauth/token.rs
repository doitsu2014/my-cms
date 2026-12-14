use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, Extension, Form, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::current_roles::{has_writer_or_admin, CurrentRoleLookup};
use crate::oauth_secrets::generate_secret;

use super::rate_limit::{ClientAddr, RateLimiter};
use super::store::{self, TokenGrant};
use super::{OAuthConfig, OAuthError, ACCESS_TTL_SECS, SCOPE_MCP_READ};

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
    let grant = TokenGrant {
        client_id: &stored.client_id,
        sub: &stored.sub,
        resource: &stored.resource,
        scope: &stored.scope,
    };
    issue_pair(ctx, cfg, &grant).await
}

/// Rotate a refresh token: single use (atomic), bound to the client it was issued to,
/// and only while the subject still holds the writer or administrator role.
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
    let Some(client_id) = stored.client_id.as_deref() else {
        tracing::warn!(reason = "refresh_without_client", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    };
    if form.client_id.as_deref() != Some(client_id) {
        tracing::warn!(reason = "client_mismatch", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    }
    if !current_role_allows(&stored.sub).await {
        tracing::warn!(sub = %stored.sub, reason = "role_missing", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    }
    let grant = TokenGrant {
        client_id,
        sub: &stored.sub,
        resource: &stored.resource,
        scope: &stored.scope,
    };
    issue_pair(ctx, cfg, &grant).await
}

async fn current_role_allows(sub: &str) -> bool {
    let Some(lookup) = CurrentRoleLookup::from_env() else {
        return false;
    };
    lookup
        .roles(sub)
        .await
        .is_some_and(|roles| has_writer_or_admin(&roles))
}

/// Two fresh secrets: `(access, refresh)`.
fn mint_pair() -> Result<(String, String), OAuthError> {
    let access = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    let refresh = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    Ok((access, refresh))
}

async fn persist_pair(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    access: &str,
    refresh: &str,
    grant: &TokenGrant<'_>,
) -> Result<(), OAuthError> {
    let access_hash = store::insert_access(ctx.conn.as_ref(), &cfg.key, access, grant)
        .await
        .map_err(|_| OAuthError::ServerError("token: insert access"))?;
    store::insert_refresh(ctx.conn.as_ref(), &cfg.key, refresh, access_hash, grant)
        .await
        .map_err(|_| OAuthError::ServerError("token: insert refresh"))
}

fn token_response(access: String, refresh: String, scope: &str) -> Json<Value> {
    Json(json!({
        "access_token": access,
        "refresh_token": refresh,
        "token_type": "Bearer",
        "expires_in": ACCESS_TTL_SECS,
        "scope": scope,
    }))
}

async fn issue_pair(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    grant: &TokenGrant<'_>,
) -> Result<Json<Value>, OAuthError> {
    let scope = if grant.scope.is_empty() {
        SCOPE_MCP_READ
    } else {
        grant.scope
    };
    let grant = TokenGrant { scope, ..*grant };
    let (access, refresh) = mint_pair()?;
    persist_pair(ctx, cfg, &access, &refresh, &grant).await?;
    tracing::info!(sub = %grant.sub, client_id = %grant.client_id, "oauth access token issued");
    Ok(token_response(access, refresh, scope))
}

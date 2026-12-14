use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Form, Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::oauth_secrets::{generate_secret, oauth_key_from_env};

use super::{mcp_resource_url, rate_limit, store, ACCESS_TTL_SECS, SCOPE_MCP_READ};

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
    headers: HeaderMap,
    Form(form): Form<TokenForm>,
) -> (StatusCode, Json<Value>) {
    if !rate_limit::allow(&headers, "token") {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error":"too_many_requests"})),
        );
    }
    let Ok(key) = oauth_key_from_env() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    };
    match form.grant_type.as_deref() {
        Some("authorization_code") => issue_from_code(&ctx, &key, &form).await,
        Some("refresh_token") => rotate_refresh(&ctx, &key, &form).await,
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"unsupported_grant_type"})),
        ),
    }
}

async fn issue_from_code(
    ctx: &DomainContext,
    key: &crate::OAuthSecretKey,
    form: &TokenForm,
) -> (StatusCode, Json<Value>) {
    let (Some(code), Some(verifier), Some(client_id), Some(redirect)) = (
        form.code.as_deref(),
        form.code_verifier.as_deref(),
        form.client_id.as_deref(),
        form.redirect_uri.as_deref(),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_request"})),
        );
    };
    let resource = form
        .resource
        .clone()
        .unwrap_or_else(mcp_resource_url);
    if resource != mcp_resource_url() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_target"})),
        );
    }
    let Ok(Some(stored)) = store::consume_code(ctx.conn.as_ref(), key, code).await else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_grant"})));
    };
    if stored.client_id != client_id || stored.redirect_uri != redirect {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_grant"})));
    }
    if stored.resource != resource {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_target"})),
        );
    }
    if s256(verifier) != stored.code_challenge {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_grant"})));
    }
    issue_pair(ctx, key, &stored.sub, &stored.resource, &stored.scope).await
}

async fn rotate_refresh(
    ctx: &DomainContext,
    key: &crate::OAuthSecretKey,
    form: &TokenForm,
) -> (StatusCode, Json<Value>) {
    let Some(refresh) = form.refresh_token.as_deref() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_request"})),
        );
    };
    let Ok(Some(stored)) = store::consume_refresh(ctx.conn.as_ref(), key, refresh).await else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_grant"})));
    };
    issue_pair(ctx, key, &stored.sub, &stored.resource, &stored.scope).await
}

async fn issue_pair(
    ctx: &DomainContext,
    key: &crate::OAuthSecretKey,
    sub: &str,
    resource: &str,
    scope: &str,
) -> (StatusCode, Json<Value>) {
    let scope = if scope.is_empty() {
        SCOPE_MCP_READ
    } else {
        scope
    };
    let Ok(access) = generate_secret() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    };
    let Ok(refresh) = generate_secret() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    };
    let Ok(access_hash) =
        store::insert_access(ctx.conn.as_ref(), key, &access, sub, resource, scope).await
    else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    };
    if store::insert_refresh(
        ctx.conn.as_ref(),
        key,
        &refresh,
        access_hash,
        sub,
        resource,
        scope,
    )
    .await
    .is_err()
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    }
    tracing::info!(sub = %sub, "oauth access token issued");
    (
        StatusCode::OK,
        Json(json!({
            "access_token": access,
            "refresh_token": refresh,
            "token_type": "Bearer",
            "expires_in": ACCESS_TTL_SECS,
            "scope": scope,
        })),
    )
}

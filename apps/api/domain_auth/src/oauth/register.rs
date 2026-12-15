use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, http::StatusCode, Extension, Json};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::rate_limit::{ClientAddr, RateLimiter};
use super::{store, OAuthConfig, OAuthError};

const MAX_REDIRECT_URIS: usize = 10;
const MAX_REDIRECT_URI_LEN: usize = 2048;
const MAX_CLIENT_NAME_CHARS: usize = 100;

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
}

/// R11c: absolute, no fragment, no script/data/file schemes, and `http` only for
/// loopback (native clients). `https` and app (custom) schemes are accepted.
pub fn validate_redirect_uri(uri: &str) -> Result<(), OAuthError> {
    if uri.is_empty() || uri.len() > MAX_REDIRECT_URI_LEN || uri.contains('#') {
        return Err(OAuthError::InvalidRedirectUri);
    }
    let url = url::Url::parse(uri).map_err(|_| OAuthError::InvalidRedirectUri)?;
    match url.scheme() {
        "javascript" | "data" | "file" | "vbscript" => Err(OAuthError::InvalidRedirectUri),
        "http" if !url.host_str().is_some_and(is_loopback_host) => {
            Err(OAuthError::InvalidRedirectUri)
        }
        _ => Ok(()),
    }
}

fn validate_metadata(body: &RegisterBody, uris: &[String]) -> Result<(), OAuthError> {
    if uris.is_empty() || uris.len() > MAX_REDIRECT_URIS {
        return Err(OAuthError::InvalidRedirectUri);
    }
    uris.iter().try_for_each(|u| validate_redirect_uri(u))?;
    if body
        .token_endpoint_auth_method
        .as_deref()
        .is_some_and(|method| method != "none")
    {
        return Err(OAuthError::InvalidClientMetadata);
    }
    if body
        .client_name
        .as_deref()
        .is_some_and(|n| n.chars().count() > MAX_CLIENT_NAME_CHARS)
    {
        return Err(OAuthError::InvalidClientMetadata);
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct RegisterBody {
    pub redirect_uris: Option<Vec<String>>,
    pub client_name: Option<String>,
    pub token_endpoint_auth_method: Option<String>,
}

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
    let uris = body.redirect_uris.clone().unwrap_or_default();
    validate_metadata(&body, &uris)?;
    let client_id = Uuid::new_v4().to_string();
    let name = body
        .client_name
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "MCP client".to_string());
    store::insert_client(ctx.conn.as_ref(), &client_id, &name, &uris)
        .await
        .map_err(|_| OAuthError::ServerError("register: insert client"))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "client_id": client_id,
            "token_endpoint_auth_method": "none",
            "redirect_uris": uris,
            "client_name": name,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        })),
    ))
}

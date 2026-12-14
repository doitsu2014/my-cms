use std::sync::Arc;

use axum::{extract::State, http::HeaderMap, http::StatusCode, Extension, Json};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::rate_limit::{ClientAddr, RateLimiter};
use super::{store, OAuthConfig, OAuthError};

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
    let uris = body.redirect_uris.unwrap_or_default();
    if uris.is_empty() || uris.iter().any(|u| u.is_empty()) {
        return Err(OAuthError::InvalidRedirectUri);
    }
    if body
        .token_endpoint_auth_method
        .as_deref()
        .is_some_and(|method| method != "none")
    {
        return Err(OAuthError::InvalidClientMetadata);
    }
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

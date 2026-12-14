use std::sync::Arc;

use axum::{extract::State, Extension, Form, Json};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{store, OAuthConfig, OAuthError};

#[derive(Debug, Deserialize)]
pub struct RevokeForm {
    pub token: Option<String>,
}

/// RFC 7009: 200 whether or not the token was known.
pub async fn revoke(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Form(form): Form<RevokeForm>,
) -> Result<Json<Value>, OAuthError> {
    let Some(token) = form.token.filter(|t| !t.is_empty()) else {
        return Err(OAuthError::InvalidRequest);
    };
    if let Err(e) = store::revoke_presented(ctx.conn.as_ref(), &cfg.key, &token).await {
        tracing::error!(error = %e, "oauth revoke: store update failed");
    }
    Ok(Json(json!({})))
}

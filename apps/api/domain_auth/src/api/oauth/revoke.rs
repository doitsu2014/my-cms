//! `POST /oauth/revoke` adapter.

use std::sync::Arc;

use axum::{extract::State, Extension, Form, Json};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::domain::config::OAuthConfig;
use crate::domain::error::OAuthError;
use crate::handlers::oauth::revoke::revoke as revoke_token;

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
    revoke_token(ctx.conn.as_ref(), &cfg.key, form.token).await?;
    Ok(Json(json!({})))
}

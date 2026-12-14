use axum::{extract::State, http::StatusCode, Form, Json};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::oauth_secrets::oauth_key_from_env;

use super::store;

#[derive(Debug, Deserialize)]
pub struct RevokeForm {
    pub token: Option<String>,
}

pub async fn revoke(
    State(ctx): State<DomainContext>,
    Form(form): Form<RevokeForm>,
) -> (StatusCode, Json<Value>) {
    let Some(token) = form.token.filter(|t| !t.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_request"})),
        );
    };
    let Ok(key) = oauth_key_from_env() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    };
    let _ = store::revoke_presented(ctx.conn.as_ref(), &key, &token).await;
    (StatusCode::OK, Json(json!({})))
}

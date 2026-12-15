//! `GET /oauth/me` (Protected): who the admin site is signed in as, with live roles.

use axum::{Extension, Json};
use domain_interface::AuthenticatedActor;
use serde_json::{json, Value};

pub async fn me(Extension(actor): Extension<AuthenticatedActor>) -> Json<Value> {
    Json(json!({
        "sub": actor.user_id,
        "email": actor.email,
        "roles": actor.app_roles,
    }))
}

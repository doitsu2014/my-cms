//! `GET /oauth/grants` and `DELETE /oauth/grants/{client_id}` adapters (Protected mount).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use domain_interface::{AuthenticatedActor, DomainContext};

use crate::handlers::oauth::grants;

pub async fn list_grants(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
) -> Response {
    match grants::list(ctx.conn.as_ref(), &actor.user_id).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => e.into_response(),
    }
}

pub async fn revoke_grant(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(client_id): Path<String>,
) -> Response {
    match grants::revoke(ctx.conn.as_ref(), &actor.user_id, &client_id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => e.into_response(),
    }
}

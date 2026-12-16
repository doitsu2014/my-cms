//! `GET /oauth/grants` and `DELETE /oauth/grants/{client_id}` adapters (Protected mount),
//! and `PUT|DELETE /oauth/clients/{client_id}/verified` (Administrator mount).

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

async fn set_verified(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    client_id: &str,
    verified: bool,
) -> Response {
    match grants::set_client_verified(ctx.conn.as_ref(), &actor.user_id, client_id, verified).await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => e.into_response(),
    }
}

pub async fn verify_client(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(client_id): Path<String>,
) -> Response {
    set_verified(&ctx, &actor, &client_id, true).await
}

pub async fn unverify_client(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(client_id): Path<String>,
) -> Response {
    set_verified(&ctx, &actor, &client_id, false).await
}

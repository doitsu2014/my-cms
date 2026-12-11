use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Extension, Json, Router,
};
use domain_auth::current_roles::CurrentRoleLookup;
use domain_interface::{AuthenticatedActor, DomainContext, Mount, RouteRegistration};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    auth::{has_writer_or_admin, lookup_from_env, mcp_audience},
    credentials::{hmac_key_from_env, issue, list_for_user, revoke},
    protocol::mcp_post,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IssuedBody {
    id: Uuid,
    credential: String,
    audience: String,
    expires_at: chrono::DateTime<chrono::Utc>,
    ttl_hours: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedBody {
    id: Uuid,
    audience: String,
    expires_at: chrono::DateTime<chrono::Utc>,
    revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    expired: bool,
}

pub fn registrations(ctx: &DomainContext) -> Vec<RouteRegistration> {
    let _ = ctx;
    vec![
        RouteRegistration {
            mount: Mount::Public,
            router: Router::new().route("/mcp", post(mcp_post)),
            prefix: "/mcp",
        },
        RouteRegistration {
            mount: Mount::Protected,
            router: Router::new()
                .route("/mcp/credentials", post(issue_credential).get(list_credentials))
                .route("/mcp/credentials/{id}/revoke", post(revoke_credential)),
            prefix: "/mcp/credentials",
        },
    ]
}

async fn issue_credential(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
) -> impl IntoResponse {
    if !issue_allowed(&actor).await {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"insufficient current role"})),
        )
            .into_response();
    }
    let Ok(key) = hmac_key_from_env() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":"server misconfigured"})),
        )
            .into_response();
    };
    let audience = mcp_audience();
    match issue(ctx.conn.as_ref(), &key, &actor.user_id, &audience).await {
        Ok(issued) => (
            StatusCode::CREATED,
            Json(IssuedBody {
                id: issued.id,
                credential: issued.plaintext,
                audience: issued.audience,
                expires_at: issued.expires_at,
                ttl_hours: crate::CREDENTIAL_TTL_HOURS,
            }),
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":"issue failed"})),
        )
            .into_response(),
    }
}

async fn list_credentials(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
) -> impl IntoResponse {
    match list_for_user(ctx.conn.as_ref(), &actor.user_id).await {
        Ok(rows) => {
            let now = chrono::Utc::now();
            Json(
                rows.into_iter()
                    .map(|r| ListedBody {
                        id: r.id,
                        audience: r.audience,
                        expires_at: r.expires_at,
                        revoked_at: r.revoked_at,
                        expired: r.expires_at <= now,
                    })
                    .collect::<Vec<_>>(),
            )
            .into_response()
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn revoke_credential(
    State(ctx): State<DomainContext>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match revoke(ctx.conn.as_ref(), &actor.user_id, id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn issue_allowed(actor: &AuthenticatedActor) -> bool {
    if let Some(lookup) = lookup_from_env() {
        return lookup
            .roles(&actor.user_id)
            .await
            .map(|r| has_writer_or_admin(&r))
            .unwrap_or(false);
    }
    false
}

#[allow(dead_code)]
fn _lookup_type_check(lookup: CurrentRoleLookup) -> CurrentRoleLookup {
    lookup
}

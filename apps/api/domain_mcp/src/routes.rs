use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::post,
    Extension, Json, Router,
};
use domain_auth::current_roles::{has_writer_or_admin, CurrentRoleLookup};
use domain_interface::{AuthenticatedActor, DomainContext, Mount, RouteRegistration};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    config::McpConfig,
    credentials::{issue, list_for_user, revoke},
    protocol::mcp_post,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IssuedBody {
    id: Uuid,
    credential: String,
    audience: String,
    expires_at: chrono::DateTime<chrono::Utc>,
    ttl_hours: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedBody {
    id: Uuid,
    audience: String,
    expires_at: chrono::DateTime<chrono::Utc>,
    revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    expired: bool,
}

/// Attach the configuration snapshot, or answer 503 when it cannot be built (the
/// gateway's `validate_config` refuses to start before this happens).
fn with_config(
    router: Router<DomainContext>,
    cfg: &Result<Arc<McpConfig>, String>,
) -> Router<DomainContext> {
    match cfg {
        Ok(cfg) => router.layer(Extension(cfg.clone())),
        Err(_) => router.layer(middleware::from_fn(
            |_req: axum::extract::Request, _next: middleware::Next| async {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(serde_json::json!({"error":"server misconfigured"})),
                )
                    .into_response()
            },
        )),
    }
}

pub fn registrations(_ctx: &DomainContext) -> Vec<RouteRegistration> {
    let cfg = McpConfig::from_env().map(Arc::new);
    if let Err(e) = &cfg {
        tracing::error!(error = %e, "mcp configuration invalid; MCP routes answer 503");
    }
    vec![
        RouteRegistration {
            mount: Mount::Public,
            router: with_config(Router::new().route("/mcp", post(mcp_post)), &cfg),
            prefix: "/mcp",
        },
        RouteRegistration {
            mount: Mount::Protected,
            router: with_config(
                Router::new()
                    .route("/mcp/credentials", post(issue_credential).get(list_credentials))
                    .route("/mcp/credentials/{id}/revoke", post(revoke_credential)),
                &cfg,
            ),
            prefix: "/mcp/credentials",
        },
    ]
}

async fn issue_credential(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<McpConfig>>,
    Extension(actor): Extension<AuthenticatedActor>,
) -> impl IntoResponse {
    if !issue_allowed(&actor).await {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"insufficient current role"})),
        )
            .into_response();
    }
    let audience = &cfg.oauth.resource_url;
    match issue(ctx.conn.as_ref(), &cfg.hmac_key, &actor.user_id, audience).await {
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
    match CurrentRoleLookup::from_env() {
        Some(lookup) => lookup
            .roles(&actor.user_id)
            .await
            .is_some_and(|r| has_writer_or_admin(&r)),
        None => false,
    }
}

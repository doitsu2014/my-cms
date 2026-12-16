//! Connected-apps rules (D5): list and revoke the caller's own third-party grants. The
//! subject always comes from the authenticated actor, never from the request.

use chrono::{DateTime, Utc};
use sea_orm::ConnectionTrait;
use serde::Serialize;

use crate::domain::error::OAuthError;
use crate::infra::oauth_store as store;

/// One connected app as the web admin shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grant {
    pub client_id: String,
    pub name: String,
    pub connected_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    /// `active`, or `expired` once its last refresh token expired without rotating.
    pub status: &'static str,
    /// Approved by an administrator.
    pub verified: bool,
}

/// The caller's connected third-party apps, newest first.
pub async fn list(conn: &impl ConnectionTrait, sub: &str) -> Result<Vec<Grant>, OAuthError> {
    let rows = store::list_grants(conn, sub)
        .await
        .map_err(|_| OAuthError::ServerError("grants: list"))?;
    Ok(rows
        .into_iter()
        .map(|row| Grant {
            client_id: row.client_id,
            name: row.name,
            connected_at: row.granted_at,
            last_used_at: row.last_used_at,
            status: if row.active { "active" } else { "expired" },
            verified: row.verified,
        })
        .collect())
}

/// Revoke all of the caller's tokens for `client_id`. False when nothing changed: another
/// user's, a first-party or an unknown client look the same.
pub async fn revoke(
    conn: &impl ConnectionTrait,
    sub: &str,
    client_id: &str,
) -> Result<bool, OAuthError> {
    let changed = store::revoke_grant(conn, sub, client_id)
        .await
        .map_err(|_| OAuthError::ServerError("grants: revoke"))?;
    if changed > 0 {
        tracing::info!(sub = %sub, client_id = %client_id, "oauth grant revoked");
    }
    Ok(changed > 0)
}

/// Administrator approval of a registered client (`verified = false` withdraws it).
/// False for an unknown or first-party client. Callers must already be administrators.
pub async fn set_client_verified(
    conn: &impl ConnectionTrait,
    admin_sub: &str,
    client_id: &str,
    verified: bool,
) -> Result<bool, OAuthError> {
    let changed = store::set_client_verified(conn, client_id, verified.then_some(admin_sub))
        .await
        .map_err(|_| OAuthError::ServerError("clients: verify"))?;
    if changed > 0 {
        tracing::info!(admin = %admin_sub, client_id = %client_id, verified, "oauth client verification changed");
    }
    Ok(changed > 0)
}

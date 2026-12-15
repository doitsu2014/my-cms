//! The one access-token verification entry point other crates use (R4).

use sea_orm::ConnectionTrait;

use crate::domain::secrets::OAuthSecretKey;
use crate::infra::oauth_store as store;

/// Who a verified access token belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessSubject {
    pub sub: String,
    pub client_id: Option<String>,
    pub scope: String,
}

/// A live access token for `audience` that carries `scope`. A DB error is logged and
/// answers `None` (fail closed).
pub async fn verify_access_token(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    audience: &str,
    scope: &str,
) -> Option<AccessSubject> {
    let rec = match store::lookup_access(conn, key, token, audience).await {
        Ok(rec) => rec?,
        Err(e) => {
            tracing::warn!(error = %e, "access token lookup failed");
            return None;
        }
    };
    if !rec.scope.split_whitespace().any(|s| s == scope) {
        return None;
    }
    if let Err(e) = store::touch_last_used(conn, key, token).await {
        tracing::warn!(error = %e, "access token last-use update failed");
    }
    Some(AccessSubject {
        sub: rec.sub,
        client_id: rec.client_id,
        scope: rec.scope,
    })
}

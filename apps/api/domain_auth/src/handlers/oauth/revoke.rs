//! Token revocation rules (RFC 7009).

use sea_orm::ConnectionTrait;

use crate::domain::error::OAuthError;
use crate::domain::secrets::OAuthSecretKey;
use crate::infra::oauth_store as store;

/// Revoke `token` if it is known. A missing token is `InvalidRequest`; a store failure
/// is logged and still answers success, so the endpoint never reveals token state.
pub async fn revoke(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: Option<String>,
) -> Result<(), OAuthError> {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Err(OAuthError::InvalidRequest);
    };
    if let Err(e) = store::revoke_presented(conn, key, &token).await {
        tracing::error!(error = %e, "oauth revoke: store update failed");
    }
    Ok(())
}

use domain_auth::oauth::store;
use domain_auth::oauth_secrets::oauth_key_from_env;
use sea_orm::ConnectionTrait;

use crate::auth::mcp_audience;
use crate::credentials::{self, VerifyError};

/// Dual Bearer: GoTrue JWT rejected, `mcp_` legacy, else OAuth access token.
pub async fn verify_bearer(
    conn: &impl ConnectionTrait,
    hmac_key: &[u8],
    token: &str,
) -> Result<String, VerifyError> {
    let audience = mcp_audience();
    if token.split('.').count() == 3 && !token.starts_with("mcp_") {
        return Err(VerifyError::GoTrueJwt);
    }
    if token.starts_with("mcp_") {
        return credentials::verify(conn, hmac_key, token, &audience).await;
    }
    let key = oauth_key_from_env().map_err(|_| VerifyError::Unknown)?;
    let rec = store::verify_access_token(conn, &key, token, &audience)
        .await
        .map_err(|_| VerifyError::Unknown)?
        .ok_or(VerifyError::Unknown)?;
    Ok(rec.sub)
}

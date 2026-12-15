use domain_auth::oauth::store;
use sea_orm::ConnectionTrait;

use crate::config::McpConfig;
use crate::credentials::{self, VerifyError};

/// Dual Bearer: GoTrue JWT rejected, `mcp_` legacy, else OAuth access token.
pub async fn verify_bearer(
    conn: &impl ConnectionTrait,
    cfg: &McpConfig,
    token: &str,
) -> Result<String, VerifyError> {
    let audience = &cfg.oauth.resource_url;
    if token.split('.').count() == 3 && !token.starts_with("mcp_") {
        return Err(VerifyError::GoTrueJwt);
    }
    if token.starts_with("mcp_") {
        return credentials::verify(conn, &cfg.hmac_key, token, audience).await;
    }
    let rec = store::verify_access_token(conn, &cfg.oauth.key, token, audience)
        .await
        .map_err(|_| VerifyError::Unknown)?
        .ok_or(VerifyError::Unknown)?;
    Ok(rec.sub)
}

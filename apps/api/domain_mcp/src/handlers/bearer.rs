//! Dual Bearer verification for `/mcp`.

use sea_orm::ConnectionTrait;

use crate::domain::config::McpConfig;
use crate::domain::credential::VerifyError;
use crate::infra::credential_store;

/// Dual Bearer: GoTrue JWT rejected, `mcp_` legacy, else OAuth access token.
pub async fn verify_bearer(
    conn: &impl ConnectionTrait,
    cfg: &McpConfig,
    token: &str,
) -> Result<String, VerifyError> {
    let audience = &cfg.oauth.resource_url;
    if domain_auth::looks_like_jwt(token) {
        return Err(VerifyError::GoTrueJwt);
    }
    if token.starts_with("mcp_") {
        return credential_store::verify(conn, &cfg.hmac_key, token, audience).await;
    }
    let subject = domain_auth::verify_access_token(
        conn,
        &cfg.oauth.key,
        token,
        audience,
        domain_auth::oauth::SCOPE_MCP_READ,
    )
    .await
    .ok_or(VerifyError::Unknown)?;
    Ok(subject.sub)
}

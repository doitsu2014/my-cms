//! Fallback `mcp_` credential rules: issue (writer or administrator only), list, revoke.

use sea_orm::ConnectionTrait;
use uuid::Uuid;

use crate::domain::config::McpConfig;
use crate::domain::credential::{CredentialRecord, IssuedCredential};
use crate::infra::credential_store;

/// Why a credential could not be issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueError {
    /// The caller no longer holds the writer or administrator role.
    Forbidden,
    /// The credential could not be stored.
    Store,
}

/// Issue a credential for `user_id`, bound to the MCP resource, after a live role check.
pub async fn issue(
    conn: &impl ConnectionTrait,
    cfg: &McpConfig,
    user_id: &str,
) -> Result<IssuedCredential, IssueError> {
    if domain_auth::current_roles_if_writer(user_id).await.is_err() {
        return Err(IssueError::Forbidden);
    }
    credential_store::issue(conn, &cfg.hmac_key, user_id, &cfg.oauth.resource_url)
        .await
        .map_err(|_| IssueError::Store)
}

/// The caller's own credentials, newest first.
pub async fn list(
    conn: &impl ConnectionTrait,
    user_id: &str,
) -> Result<Vec<CredentialRecord>, sea_orm::DbErr> {
    credential_store::list_for_user(conn, user_id).await
}

/// Revoke one of the caller's own credentials. False when none matched.
pub async fn revoke(
    conn: &impl ConnectionTrait,
    user_id: &str,
    id: Uuid,
) -> Result<bool, sea_orm::DbErr> {
    credential_store::revoke(conn, user_id, id).await
}

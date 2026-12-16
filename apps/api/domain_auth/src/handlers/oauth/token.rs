//! Token endpoint rules: code exchange (PKCE, single use) and refresh rotation.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use sea_orm::ConnectionTrait;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::domain::config::{OAuthConfig, SCOPE_CMS_API, SCOPE_MCP_READ};
use crate::domain::error::OAuthError;
use crate::domain::secrets::generate_secret;
use crate::infra::oauth_store::{self as store, TokenGrant};

#[derive(Debug, Deserialize)]
pub struct TokenForm {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub code_verifier: Option<String>,
    pub resource: Option<String>,
    pub refresh_token: Option<String>,
}

/// A freshly issued token pair.
pub struct IssuedTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub scope: String,
}

impl std::fmt::Debug for IssuedTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedTokens")
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .field("scope", &self.scope)
            .finish()
    }
}

fn s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// `grant_type=authorization_code`: the code is consumed once, and the client,
/// redirect URI, resource and PKCE verifier must all match what it was issued for.
pub async fn exchange_code(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    form: &TokenForm,
) -> Result<IssuedTokens, OAuthError> {
    let (Some(code), Some(verifier), Some(client_id), Some(redirect)) = (
        form.code.as_deref(),
        form.code_verifier.as_deref(),
        form.client_id.as_deref(),
        form.redirect_uri.as_deref(),
    ) else {
        return Err(OAuthError::InvalidRequest);
    };
    let requested = form.resource.as_deref();
    if requested.is_some_and(|r| r != cfg.resource_url && r != cfg.api_resource_url) {
        return Err(OAuthError::InvalidTarget);
    }
    let Ok(Some(stored)) = store::consume_code(conn, &cfg.key, code).await else {
        return Err(OAuthError::InvalidGrant);
    };
    if stored.client_id != client_id || stored.redirect_uri != redirect {
        return Err(OAuthError::InvalidGrant);
    }
    if requested.is_some_and(|r| r != stored.resource) {
        return Err(OAuthError::InvalidTarget);
    }
    if s256(verifier) != stored.code_challenge {
        return Err(OAuthError::InvalidGrant);
    }
    let grant = TokenGrant {
        client_id: &stored.client_id,
        sub: &stored.sub,
        resource: &stored.resource,
        scope: &stored.scope,
    };
    issue_pair(conn, cfg, &grant, Some(Utc::now())).await
}

/// Rotate a refresh token: single use (atomic), bound to the client it was issued to,
/// and only while the subject still holds the writer or administrator role.
pub async fn rotate_refresh(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    form: &TokenForm,
) -> Result<IssuedTokens, OAuthError> {
    let Some(refresh) = form.refresh_token.as_deref() else {
        return Err(OAuthError::InvalidRequest);
    };
    let Ok(Some(stored)) = store::consume_refresh(conn, &cfg.key, refresh).await else {
        return Err(OAuthError::InvalidGrant);
    };
    let Some(client_id) = stored.client_id.as_deref() else {
        tracing::warn!(reason = "refresh_without_client", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    };
    if form.client_id.as_deref() != Some(client_id) {
        tracing::warn!(reason = "client_mismatch", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    }
    if !current_role_allows(&stored.sub).await {
        tracing::warn!(sub = %stored.sub, reason = "role_missing", "oauth refresh denied");
        return Err(OAuthError::InvalidGrant);
    }
    let grant = TokenGrant {
        client_id,
        sub: &stored.sub,
        resource: &stored.resource,
        scope: &stored.scope,
    };
    issue_pair(conn, cfg, &grant, stored.granted_at).await
}

async fn current_role_allows(sub: &str) -> bool {
    crate::domain::roles::current_roles_if_writer(sub)
        .await
        .is_ok()
}

/// Two fresh secrets: `(access, refresh)`.
fn mint_pair() -> Result<(String, String), OAuthError> {
    let access = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    let refresh = generate_secret().map_err(|_| OAuthError::ServerError("token: rng"))?;
    Ok((access, refresh))
}

async fn persist_pair(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    access: &str,
    refresh: &str,
    grant: &TokenGrant<'_>,
    granted_at: Option<DateTime<Utc>>,
) -> Result<(), OAuthError> {
    let access_hash = store::insert_access(conn, &cfg.key, access, grant)
        .await
        .map_err(|_| OAuthError::ServerError("token: insert access"))?;
    store::insert_refresh_granted(conn, &cfg.key, refresh, access_hash, grant, granted_at)
        .await
        .map_err(|_| OAuthError::ServerError("token: insert refresh"))
}

async fn issue_pair(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    grant: &TokenGrant<'_>,
    granted_at: Option<DateTime<Utc>>,
) -> Result<IssuedTokens, OAuthError> {
    let scope = match grant.scope {
        "" if grant.resource == cfg.api_resource_url => SCOPE_CMS_API,
        "" => SCOPE_MCP_READ,
        scope => scope,
    };
    let grant = TokenGrant { scope, ..*grant };
    let (access, refresh) = mint_pair()?;
    persist_pair(conn, cfg, &access, &refresh, &grant, granted_at).await?;
    tracing::info!(sub = %grant.sub, client_id = %grant.client_id, "oauth access token issued");
    Ok(IssuedTokens {
        access_token: access,
        refresh_token: refresh,
        scope: scope.to_string(),
    })
}

#[cfg(test)]
mod tests {
    //! PKCE, single use and rotation at the handler level: a test database, no HTTP server.
    use super::*;
    use crate::domain::config::test_config;
    use crate::infra::oauth_store::NewCode;
    use crate::test_lock::ENV_LOCK;
    use sea_orm::DatabaseConnection;
    use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};

    /// Golden: RFC 7636 appendix B PKCE S256 vector (must survive digest crate upgrades).
    #[test]
    fn s256_matches_rfc7636_vector() {
        assert_eq!(
            s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    const VERIFIER: &str = "handler-test-code-verifier-0123456789-abcdefghijk";
    const REDIRECT: &str = "http://127.0.0.1/cb";
    const SUB: &str = "5c9c81c9-95d4-45de-8599-613230dc807f";

    async fn db() -> DatabaseConnection {
        let space = setup_test_space().await;
        let db = space.postgres.get_database_connection().await;
        crate::migrations::run(&db).await.expect("oauth migrations");
        space.keep_until_exit();
        db
    }

    async fn stored_code(db: &DatabaseConnection, cfg: &OAuthConfig) -> String {
        let code = generate_secret().unwrap();
        let challenge = s256(VERIFIER);
        let new = NewCode {
            code: &code,
            client_id: "client-1",
            redirect_uri: REDIRECT,
            resource: &cfg.resource_url,
            scope: SCOPE_MCP_READ,
            sub: SUB,
            code_challenge: &challenge,
        };
        store::insert_code(db, &cfg.key, &new).await.unwrap();
        code
    }

    fn code_form(code: &str, verifier: &str) -> TokenForm {
        TokenForm {
            grant_type: Some("authorization_code".into()),
            code: Some(code.into()),
            redirect_uri: Some(REDIRECT.into()),
            client_id: Some("client-1".into()),
            code_verifier: Some(verifier.into()),
            resource: None,
            refresh_token: None,
        }
    }

    fn refresh_form(refresh: &str, client_id: &str) -> TokenForm {
        TokenForm {
            grant_type: Some("refresh_token".into()),
            code: None,
            redirect_uri: None,
            client_id: Some(client_id.into()),
            code_verifier: None,
            resource: None,
            refresh_token: Some(refresh.into()),
        }
    }

    async fn stored_refresh(db: &DatabaseConnection, cfg: &OAuthConfig) -> String {
        let (access, refresh) = mint_pair().unwrap();
        let grant = TokenGrant {
            client_id: "client-1",
            sub: SUB,
            resource: &cfg.resource_url,
            scope: SCOPE_MCP_READ,
        };
        persist_pair(db, cfg, &access, &refresh, &grant, Some(Utc::now()))
            .await
            .unwrap();
        refresh
    }

    #[tokio::test]
    async fn wrong_code_verifier_is_invalid_grant() {
        let (db, cfg) = (db().await, test_config(false));
        let code = stored_code(&db, &cfg).await;
        let wrong = code_form(&code, "another-verifier-0123456789-abcdefghijklmnop");
        assert_eq!(
            exchange_code(&db, &cfg, &wrong).await.unwrap_err(),
            OAuthError::InvalidGrant
        );
    }

    #[tokio::test]
    async fn reused_code_is_invalid_grant() {
        let (db, cfg) = (db().await, test_config(false));
        let code = stored_code(&db, &cfg).await;
        let first = exchange_code(&db, &cfg, &code_form(&code, VERIFIER)).await;
        assert!(first.is_ok(), "first exchange succeeds");
        assert_eq!(
            exchange_code(&db, &cfg, &code_form(&code, VERIFIER))
                .await
                .unwrap_err(),
            OAuthError::InvalidGrant
        );
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the role lookup reads env per call
    async fn reused_refresh_token_is_invalid_grant() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let roles = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": SUB,
                "app_metadata": {"roles": [crate::domain::roles::WRITER_ROLE]}
            })))
            .mount(&roles)
            .await;
        std::env::set_var("SUPABASE_INTERNAL_URL", roles.uri());
        std::env::set_var("SUPABASE_SERVICE_ROLE_KEY", "service");
        let (db, cfg) = (db().await, test_config(false));
        let refresh = stored_refresh(&db, &cfg).await;
        let first = rotate_refresh(&db, &cfg, &refresh_form(&refresh, "client-1")).await;
        let second = rotate_refresh(&db, &cfg, &refresh_form(&refresh, "client-1")).await;
        std::env::remove_var("SUPABASE_INTERNAL_URL");
        std::env::remove_var("SUPABASE_SERVICE_ROLE_KEY");
        assert!(first.is_ok(), "first rotation succeeds");
        assert_eq!(second.unwrap_err(), OAuthError::InvalidGrant);
    }

    #[tokio::test]
    async fn refresh_from_another_client_is_invalid_grant() {
        let (db, cfg) = (db().await, test_config(false));
        let refresh = stored_refresh(&db, &cfg).await;
        assert_eq!(
            rotate_refresh(&db, &cfg, &refresh_form(&refresh, "client-2"))
                .await
                .unwrap_err(),
            OAuthError::InvalidGrant
        );
    }
}

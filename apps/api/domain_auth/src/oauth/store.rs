//! OAuth persistence. Secrets are stored only as keyed hashes; single use, expiry and
//! revocation are decided in SQL so a concurrent replay cannot succeed twice.

use chrono::{Duration, Utc};
use sea_orm::{ConnectionTrait, DatabaseBackend, QueryResult, Statement, Value};

use crate::oauth_secrets::{OAuthSecretKey, OAuthSecretPurpose};

use super::{ACCESS_TTL_SECS, CODE_TTL_SECS, REFRESH_TTL_SECS};

#[derive(Debug, Clone)]
pub struct OauthClient {
    pub client_id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AuthorizationCode {
    pub client_id: String,
    pub redirect_uri: String,
    pub resource: String,
    pub scope: String,
    pub sub: String,
    pub code_challenge: String,
}

/// A code to store (the plaintext `code` is hashed, never stored).
#[derive(Clone, Copy)]
pub struct NewCode<'a> {
    pub code: &'a str,
    pub client_id: &'a str,
    pub redirect_uri: &'a str,
    pub resource: &'a str,
    pub scope: &'a str,
    pub sub: &'a str,
    pub code_challenge: &'a str,
}

impl std::fmt::Debug for NewCode<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewCode")
            .field("code", &"[REDACTED]")
            .field("client_id", &self.client_id)
            .field("sub", &self.sub)
            .finish()
    }
}

/// Who a token pair is issued to.
#[derive(Debug, Clone, Copy)]
pub struct TokenGrant<'a> {
    pub client_id: &'a str,
    pub sub: &'a str,
    pub resource: &'a str,
    pub scope: &'a str,
}

#[derive(Debug, Clone)]
pub struct AccessRecord {
    pub sub: String,
    pub resource: String,
    pub scope: String,
}

#[derive(Debug, Clone)]
pub struct RefreshRecord {
    /// `None` for rows written before the client-binding migration (not refreshable).
    pub client_id: Option<String>,
    pub sub: String,
    pub resource: String,
    pub scope: String,
}

fn hash_value(key: &OAuthSecretKey, purpose: OAuthSecretPurpose, secret: &str) -> Value {
    Value::from(key.hash(purpose, secret).to_vec())
}

fn stmt<I: IntoIterator<Item = Value>>(sql: &str, values: I) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, values)
}

pub async fn insert_client(
    conn: &impl ConnectionTrait,
    client_id: &str,
    name: &str,
    redirect_uris: &[String],
) -> Result<(), sea_orm::DbErr> {
    let uris = serde_json::to_string(redirect_uris).unwrap_or_else(|_| "[]".into());
    conn.execute(stmt(
        r#"INSERT INTO oauth_clients (client_id, name, redirect_uris, token_endpoint_auth_method)
           VALUES ($1, $2, $3, 'none')"#,
        [client_id.into(), name.into(), uris.into()],
    ))
    .await?;
    Ok(())
}

pub async fn get_client(
    conn: &impl ConnectionTrait,
    client_id: &str,
) -> Result<Option<OauthClient>, sea_orm::DbErr> {
    let row = conn
        .query_one(stmt(
            "SELECT client_id, name, redirect_uris FROM oauth_clients WHERE client_id = $1",
            [client_id.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let uris: String = row.try_get("", "redirect_uris")?;
    let redirect_uris: Vec<String> = serde_json::from_str(&uris).unwrap_or_default();
    Ok(Some(OauthClient {
        client_id: row.try_get("", "client_id")?,
        name: row.try_get("", "name")?,
        redirect_uris,
    }))
}

pub async fn insert_code(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    new: &NewCode<'_>,
) -> Result<(), sea_orm::DbErr> {
    let expires = Utc::now() + Duration::seconds(CODE_TTL_SECS);
    conn.execute(stmt(
        r#"INSERT INTO oauth_authorization_codes
           (code_hash, client_id, redirect_uri, resource, scope, sub, code_challenge, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        [
            hash_value(key, OAuthSecretPurpose::AuthorizationCode, new.code),
            new.client_id.into(),
            new.redirect_uri.into(),
            new.resource.into(),
            new.scope.into(),
            new.sub.into(),
            new.code_challenge.into(),
            expires.into(),
        ],
    ))
    .await?;
    Ok(())
}

fn code_from_row(row: &QueryResult) -> Result<AuthorizationCode, sea_orm::DbErr> {
    Ok(AuthorizationCode {
        client_id: row.try_get("", "client_id")?,
        redirect_uri: row.try_get("", "redirect_uri")?,
        resource: row.try_get("", "resource")?,
        scope: row.try_get("", "scope")?,
        sub: row.try_get("", "sub")?,
        code_challenge: row.try_get("", "code_challenge")?,
    })
}

/// Mark a live code used and return it, in one statement: of two concurrent calls with
/// the same code only one gets a row.
pub async fn consume_code(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    code: &str,
) -> Result<Option<AuthorizationCode>, sea_orm::DbErr> {
    let row = conn
        .query_one(stmt(
            r#"UPDATE oauth_authorization_codes SET used_at = NOW()
               WHERE code_hash = $1 AND used_at IS NULL AND expires_at > NOW()
               RETURNING client_id, redirect_uri, resource, scope, sub, code_challenge"#,
            [hash_value(key, OAuthSecretPurpose::AuthorizationCode, code)],
        ))
        .await?;
    row.as_ref().map(code_from_row).transpose()
}

/// Store an access token; returns its hash (linked from the refresh row).
pub async fn insert_access(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    grant: &TokenGrant<'_>,
) -> Result<Vec<u8>, sea_orm::DbErr> {
    let hash = key.hash(OAuthSecretPurpose::AccessToken, token).to_vec();
    let expires = Utc::now() + Duration::seconds(ACCESS_TTL_SECS);
    conn.execute(stmt(
        r#"INSERT INTO oauth_access_tokens (token_hash, client_id, sub, resource, scope, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6)"#,
        [
            Value::from(hash.clone()),
            grant.client_id.into(),
            grant.sub.into(),
            grant.resource.into(),
            grant.scope.into(),
            expires.into(),
        ],
    ))
    .await?;
    Ok(hash)
}

pub async fn insert_refresh(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    access_hash: Vec<u8>,
    grant: &TokenGrant<'_>,
) -> Result<(), sea_orm::DbErr> {
    let expires = Utc::now() + Duration::seconds(REFRESH_TTL_SECS);
    conn.execute(stmt(
        r#"INSERT INTO oauth_refresh_tokens
           (token_hash, access_hash, client_id, sub, resource, scope, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
        [
            hash_value(key, OAuthSecretPurpose::RefreshToken, token),
            Value::from(access_hash),
            grant.client_id.into(),
            grant.sub.into(),
            grant.resource.into(),
            grant.scope.into(),
            expires.into(),
        ],
    ))
    .await?;
    Ok(())
}

/// A live (not revoked, not expired) access token for `expected_resource`.
pub async fn lookup_access(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    expected_resource: &str,
) -> Result<Option<AccessRecord>, sea_orm::DbErr> {
    let row = conn
        .query_one(stmt(
            r#"SELECT sub, resource, scope FROM oauth_access_tokens
               WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > NOW()
                 AND resource = $2"#,
            [
                hash_value(key, OAuthSecretPurpose::AccessToken, token),
                expected_resource.into(),
            ],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(AccessRecord {
        sub: row.try_get("", "sub")?,
        resource: row.try_get("", "resource")?,
        scope: row.try_get("", "scope")?,
    }))
}

/// Revoke a live refresh token and return it, in one statement (rotation).
pub async fn consume_refresh(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
) -> Result<Option<RefreshRecord>, sea_orm::DbErr> {
    let row = conn
        .query_one(stmt(
            r#"UPDATE oauth_refresh_tokens SET revoked_at = NOW()
               WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > NOW()
               RETURNING client_id, sub, resource, scope"#,
            [hash_value(key, OAuthSecretPurpose::RefreshToken, token)],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(RefreshRecord {
        client_id: row.try_get("", "client_id")?,
        sub: row.try_get("", "sub")?,
        resource: row.try_get("", "resource")?,
        scope: row.try_get("", "scope")?,
    }))
}

/// RFC 7009 revocation of an access or refresh token. Revoking a refresh token also
/// revokes the access token issued with it. True if any row changed.
pub async fn revoke_presented(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
) -> Result<bool, sea_orm::DbErr> {
    let access = hash_value(key, OAuthSecretPurpose::AccessToken, token);
    let refresh = hash_value(key, OAuthSecretPurpose::RefreshToken, token);
    let mut changed = conn
        .execute(stmt(
            "UPDATE oauth_access_tokens SET revoked_at = NOW() WHERE token_hash = $1 AND revoked_at IS NULL",
            [access],
        ))
        .await?
        .rows_affected();
    changed += conn
        .execute(stmt(
            r#"UPDATE oauth_access_tokens SET revoked_at = NOW()
               WHERE revoked_at IS NULL
                 AND token_hash IN (SELECT access_hash FROM oauth_refresh_tokens WHERE token_hash = $1)"#,
            [refresh.clone()],
        ))
        .await?
        .rows_affected();
    changed += conn
        .execute(stmt(
            "UPDATE oauth_refresh_tokens SET revoked_at = NOW() WHERE token_hash = $1 AND revoked_at IS NULL",
            [refresh],
        ))
        .await?
        .rows_affected();
    Ok(changed > 0)
}

/// Delete codes and tokens that expired more than `grace` ago. Returns the row count.
pub async fn purge_expired(
    conn: &impl ConnectionTrait,
    grace: Duration,
) -> Result<u64, sea_orm::DbErr> {
    let cutoff = Utc::now() - grace;
    let mut removed = 0;
    for table in [
        "oauth_authorization_codes",
        "oauth_access_tokens",
        "oauth_refresh_tokens",
    ] {
        removed += conn
            .execute(stmt(
                &format!("DELETE FROM {table} WHERE expires_at < $1"),
                [cutoff.into()],
            ))
            .await?
            .rows_affected();
    }
    Ok(removed)
}

/// Mark every code used and every token revoked (what a restore does, R8).
pub async fn invalidate_all(conn: &impl ConnectionTrait) -> Result<(), sea_orm::DbErr> {
    for sql in [
        "UPDATE oauth_authorization_codes SET used_at = NOW() WHERE used_at IS NULL",
        "UPDATE oauth_access_tokens SET revoked_at = NOW() WHERE revoked_at IS NULL",
        "UPDATE oauth_refresh_tokens SET revoked_at = NOW() WHERE revoked_at IS NULL",
    ] {
        conn.execute_unprepared(sql).await?;
    }
    Ok(())
}

/// Verify an opaque access token for the MCP resource (hashed with AccessToken purpose).
pub async fn verify_access_token(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    expected_resource: &str,
) -> Result<Option<AccessRecord>, sea_orm::DbErr> {
    let rec = lookup_access(conn, key, token, expected_resource).await?;
    Ok(rec.filter(|r| r.scope.split_whitespace().any(|s| s == super::SCOPE_MCP_READ)))
}

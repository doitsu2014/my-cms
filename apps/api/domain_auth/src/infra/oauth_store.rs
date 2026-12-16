//! OAuth persistence. Secrets are stored only as keyed hashes; single use, expiry and
//! revocation are decided in SQL so a concurrent replay cannot succeed twice.

use chrono::{DateTime, Duration, Utc};
use sea_orm::{ConnectionTrait, DatabaseBackend, QueryResult, Statement, Value};

use crate::domain::config::{ACCESS_TTL_SECS, CODE_TTL_SECS, REFRESH_TTL_SECS, SCOPE_MCP_READ};
use crate::domain::secrets::{OAuthSecretKey, OAuthSecretPurpose};

#[derive(Debug, Clone)]
pub struct OauthClient {
    pub name: String,
    pub redirect_uris: Vec<String>,
    /// Set only by the startup upsert of `cms-admin`; dynamic registration never sets it.
    pub first_party: bool,
    /// Approved by an administrator (`verified_at` set); never set by registration.
    pub verified: bool,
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
    pub client_id: Option<String>,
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
    /// When the grant was first made; carried across rotation (`None` before M1).
    pub granted_at: Option<DateTime<Utc>>,
}

/// One connected app of a user (D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRow {
    pub client_id: String,
    pub name: String,
    pub granted_at: Option<DateTime<Utc>>,
    pub active: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub verified: bool,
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

/// The first-party admin client (R20): fixed id, its single redirect URI on the web
/// origin, no secret, consent skipped. Upserted at startup because the URI depends on env.
pub const FIRST_PARTY_CLIENT_ID: &str = "cms-admin";

pub async fn ensure_first_party_client(
    conn: &impl ConnectionTrait,
    cfg: &crate::domain::config::OAuthConfig,
) -> Result<(), sea_orm::DbErr> {
    let uris = serde_json::to_string(&[format!("{}/admin/auth/callback", cfg.web_origin)])
        .unwrap_or_else(|_| "[]".into());
    conn.execute(stmt(
        r#"INSERT INTO oauth_clients
           (client_id, name, redirect_uris, token_endpoint_auth_method, first_party)
           VALUES ($1, 'My CMS admin', $2, 'none', TRUE)
           ON CONFLICT (client_id) DO UPDATE
           SET redirect_uris = EXCLUDED.redirect_uris, first_party = TRUE"#,
        [FIRST_PARTY_CLIENT_ID.into(), uris.into()],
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
            "SELECT name, redirect_uris, first_party, verified_at IS NOT NULL AS verified FROM oauth_clients WHERE client_id = $1",
            [client_id.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let uris: String = row.try_get("", "redirect_uris")?;
    let redirect_uris: Vec<String> = serde_json::from_str(&uris).unwrap_or_default();
    Ok(Some(OauthClient {
        name: row.try_get("", "name")?,
        redirect_uris,
        first_party: row.try_get("", "first_party")?,
        verified: row.try_get("", "verified")?,
    }))
}

/// Approve (`by = Some(admin sub)`) or un-approve (`None`) a third-party client. Returns
/// the rows changed: 0 for an unknown or first-party client.
pub async fn set_client_verified(
    conn: &impl ConnectionTrait,
    client_id: &str,
    by: Option<&str>,
) -> Result<u64, sea_orm::DbErr> {
    Ok(conn
        .execute(stmt(
            r#"UPDATE oauth_clients
               SET verified_by = $2::text,
                   verified_at = CASE WHEN $2::text IS NULL THEN NULL ELSE NOW() END
               WHERE client_id = $1 AND first_party = FALSE"#,
            [client_id.into(), by.map(str::to_owned).into()],
        ))
        .await?
        .rows_affected())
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
    insert_refresh_granted(conn, key, token, access_hash, grant, Some(Utc::now())).await
}

/// `insert_refresh` with an explicit grant time: now on a code exchange, the consumed
/// row's value on rotation.
pub async fn insert_refresh_granted(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    access_hash: Vec<u8>,
    grant: &TokenGrant<'_>,
    granted_at: Option<DateTime<Utc>>,
) -> Result<(), sea_orm::DbErr> {
    let expires = Utc::now() + Duration::seconds(REFRESH_TTL_SECS);
    conn.execute(stmt(
        r#"INSERT INTO oauth_refresh_tokens
           (token_hash, access_hash, client_id, sub, resource, scope, expires_at, granted_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        [
            hash_value(key, OAuthSecretPurpose::RefreshToken, token),
            Value::from(access_hash),
            grant.client_id.into(),
            grant.sub.into(),
            grant.resource.into(),
            grant.scope.into(),
            expires.into(),
            granted_at.into(),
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
            r#"SELECT sub, client_id, resource, scope FROM oauth_access_tokens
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
        client_id: row.try_get("", "client_id")?,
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
               RETURNING client_id, sub, resource, scope, granted_at"#,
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
        granted_at: row.try_get("", "granted_at")?,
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

/// The user's connected third-party apps: one row per client with a live (unrevoked)
/// refresh chain. First-party clients are never listed.
pub async fn list_grants(
    conn: &impl ConnectionTrait,
    sub: &str,
) -> Result<Vec<GrantRow>, sea_orm::DbErr> {
    let rows = conn
        .query_all(stmt(
            r#"SELECT r.client_id, c.name, MIN(r.granted_at) AS granted_at,
                      c.verified_at IS NOT NULL AS verified,
                      BOOL_OR(r.expires_at > NOW()) AS active,
                      (SELECT MAX(a.last_used_at) FROM oauth_access_tokens a
                         WHERE a.sub = $1 AND a.client_id = r.client_id) AS last_used_at
               FROM oauth_refresh_tokens r JOIN oauth_clients c ON c.client_id = r.client_id
               WHERE r.sub = $1 AND r.revoked_at IS NULL AND c.first_party = FALSE
               GROUP BY r.client_id, c.name, c.verified_at ORDER BY granted_at DESC NULLS LAST"#,
            [sub.into()],
        ))
        .await?;
    rows.iter()
        .map(|row| {
            Ok(GrantRow {
                client_id: row.try_get("", "client_id")?,
                name: row.try_get("", "name")?,
                granted_at: row.try_get("", "granted_at")?,
                active: row.try_get("", "active")?,
                last_used_at: row.try_get("", "last_used_at")?,
                verified: row.try_get("", "verified")?,
            })
        })
        .collect()
}

/// Revoke every live access and refresh token of `sub` for a third-party `client_id`.
/// Returns the number of rows changed (0 for another user's, a first-party or an
/// unknown client).
pub async fn revoke_grant(
    conn: &impl ConnectionTrait,
    sub: &str,
    client_id: &str,
) -> Result<u64, sea_orm::DbErr> {
    let mut changed = 0;
    for table in ["oauth_access_tokens", "oauth_refresh_tokens"] {
        changed += conn
            .execute(stmt(
                &format!(
                    r#"UPDATE {table} t SET revoked_at = NOW() FROM oauth_clients c
                       WHERE c.client_id = t.client_id AND c.first_party = FALSE
                         AND t.sub = $1 AND t.client_id = $2 AND t.revoked_at IS NULL"#
                ),
                [sub.into(), client_id.into()],
            ))
            .await?
            .rows_affected();
    }
    Ok(changed)
}

/// Record use of an access token, at most one write per minute per token.
pub async fn touch_last_used(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
) -> Result<(), sea_orm::DbErr> {
    conn.execute(stmt(
        r#"UPDATE oauth_access_tokens SET last_used_at = NOW()
           WHERE token_hash = $1
             AND (last_used_at IS NULL OR last_used_at < NOW() - INTERVAL '60 seconds')"#,
        [hash_value(key, OAuthSecretPurpose::AccessToken, token)],
    ))
    .await?;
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
    Ok(rec.filter(|r| r.scope.split_whitespace().any(|s| s == SCOPE_MCP_READ)))
}

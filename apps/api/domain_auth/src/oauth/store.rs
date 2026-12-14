use chrono::{Duration, Utc};
use sea_orm::{ConnectionTrait, DatabaseBackend, Statement, Value};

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

#[derive(Debug, Clone)]
pub struct AccessRecord {
    pub sub: String,
    pub resource: String,
    pub scope: String,
}

fn hash_bytes(key: &OAuthSecretKey, purpose: OAuthSecretPurpose, secret: &str) -> Vec<u8> {
    key.hash(purpose, secret).to_vec()
}

pub async fn insert_client(
    conn: &impl ConnectionTrait,
    client_id: &str,
    name: &str,
    redirect_uris: &[String],
) -> Result<(), sea_orm::DbErr> {
    let uris = serde_json::to_string(redirect_uris).unwrap_or_else(|_| "[]".into());
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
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
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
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
    code: &str,
    client_id: &str,
    redirect_uri: &str,
    resource: &str,
    scope: &str,
    sub: &str,
    code_challenge: &str,
) -> Result<(), sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::AuthorizationCode, code);
    let expires = Utc::now() + Duration::seconds(CODE_TTL_SECS);
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"INSERT INTO oauth_authorization_codes
           (code_hash, client_id, redirect_uri, resource, scope, sub, code_challenge, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        [
            Value::from(hash),
            client_id.into(),
            redirect_uri.into(),
            resource.into(),
            scope.into(),
            sub.into(),
            code_challenge.into(),
            expires.into(),
        ],
    ))
    .await?;
    Ok(())
}

pub async fn consume_code(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    code: &str,
) -> Result<Option<AuthorizationCode>, sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::AuthorizationCode, code);
    let row = conn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"SELECT client_id, redirect_uri, resource, scope, sub, code_challenge, expires_at, used_at
               FROM oauth_authorization_codes WHERE code_hash = $1"#,
            [Value::from(hash.clone())],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let used: Option<chrono::DateTime<Utc>> = row.try_get("", "used_at").ok().flatten();
    if used.is_some() {
        return Ok(None);
    }
    let expires: chrono::DateTime<Utc> = row.try_get("", "expires_at")?;
    if expires <= Utc::now() {
        return Ok(None);
    }
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE oauth_authorization_codes SET used_at = NOW() WHERE code_hash = $1 AND used_at IS NULL",
        [Value::from(hash)],
    ))
    .await?;
    Ok(Some(AuthorizationCode {
        client_id: row.try_get("", "client_id")?,
        redirect_uri: row.try_get("", "redirect_uri")?,
        resource: row.try_get("", "resource")?,
        scope: row.try_get("", "scope")?,
        sub: row.try_get("", "sub")?,
        code_challenge: row.try_get("", "code_challenge")?,
    }))
}

pub async fn insert_access(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    sub: &str,
    resource: &str,
    scope: &str,
) -> Result<Vec<u8>, sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::AccessToken, token);
    let expires = Utc::now() + Duration::seconds(ACCESS_TTL_SECS);
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"INSERT INTO oauth_access_tokens (token_hash, sub, resource, scope, expires_at)
           VALUES ($1, $2, $3, $4, $5)"#,
        [
            Value::from(hash.clone()),
            sub.into(),
            resource.into(),
            scope.into(),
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
    sub: &str,
    resource: &str,
    scope: &str,
) -> Result<(), sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::RefreshToken, token);
    let expires = Utc::now() + Duration::seconds(REFRESH_TTL_SECS);
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"INSERT INTO oauth_refresh_tokens (token_hash, access_hash, sub, resource, scope, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6)"#,
        [
            Value::from(hash),
            Value::from(access_hash),
            sub.into(),
            resource.into(),
            scope.into(),
            expires.into(),
        ],
    ))
    .await?;
    Ok(())
}

pub async fn lookup_access(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
    expected_resource: &str,
) -> Result<Option<AccessRecord>, sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::AccessToken, token);
    let row = conn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"SELECT sub, resource, scope, expires_at, revoked_at
               FROM oauth_access_tokens WHERE token_hash = $1"#,
            [Value::from(hash)],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let revoked: Option<chrono::DateTime<Utc>> = row.try_get("", "revoked_at").ok().flatten();
    if revoked.is_some() {
        return Ok(None);
    }
    let expires: chrono::DateTime<Utc> = row.try_get("", "expires_at")?;
    if expires <= Utc::now() {
        return Ok(None);
    }
    let resource: String = row.try_get("", "resource")?;
    if resource != expected_resource {
        return Ok(None);
    }
    Ok(Some(AccessRecord {
        sub: row.try_get("", "sub")?,
        resource,
        scope: row.try_get("", "scope")?,
    }))
}

#[derive(Debug, Clone)]
pub struct RefreshRecord {
    pub sub: String,
    pub resource: String,
    pub scope: String,
}

pub async fn consume_refresh(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
) -> Result<Option<RefreshRecord>, sea_orm::DbErr> {
    let hash = hash_bytes(key, OAuthSecretPurpose::RefreshToken, token);
    let row = conn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"SELECT sub, resource, scope, expires_at, revoked_at
               FROM oauth_refresh_tokens WHERE token_hash = $1"#,
            [Value::from(hash.clone())],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let revoked: Option<chrono::DateTime<Utc>> = row.try_get("", "revoked_at").ok().flatten();
    if revoked.is_some() {
        return Ok(None);
    }
    let expires: chrono::DateTime<Utc> = row.try_get("", "expires_at")?;
    if expires <= Utc::now() {
        return Ok(None);
    }
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE oauth_refresh_tokens SET revoked_at = NOW() WHERE token_hash = $1 AND revoked_at IS NULL",
        [Value::from(hash)],
    ))
    .await?;
    Ok(Some(RefreshRecord {
        sub: row.try_get("", "sub")?,
        resource: row.try_get("", "resource")?,
        scope: row.try_get("", "scope")?,
    }))
}

pub async fn revoke_presented(
    conn: &impl ConnectionTrait,
    key: &OAuthSecretKey,
    token: &str,
) -> Result<bool, sea_orm::DbErr> {
    let access = hash_bytes(key, OAuthSecretPurpose::AccessToken, token);
    let refresh = hash_bytes(key, OAuthSecretPurpose::RefreshToken, token);
    let a = conn
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE oauth_access_tokens SET revoked_at = NOW() WHERE token_hash = $1 AND revoked_at IS NULL",
            [Value::from(access)],
        ))
        .await?
        .rows_affected();
    let r = conn
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE oauth_refresh_tokens SET revoked_at = NOW() WHERE token_hash = $1 AND revoked_at IS NULL",
            [Value::from(refresh)],
        ))
        .await?
        .rows_affected();
    Ok(a + r > 0)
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

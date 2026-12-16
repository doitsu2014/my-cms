//! MCP credential persistence: issue, list, revoke and verify against `mcp_credentials`.

use chrono::{Duration, Utc};
use hmac::{KeyInit, Mac};
use rand::Rng;
use sea_orm::{ConnectionTrait, DatabaseBackend, Statement, Value};
use uuid::Uuid;

use crate::domain::credential::{
    hash_secret, parse_plaintext, CredentialRecord, HmacSha256, IssuedCredential, VerifyError,
};
use crate::CREDENTIAL_TTL_HOURS;

pub async fn issue(
    conn: &impl ConnectionTrait,
    hmac_key: &[u8],
    user_id: &str,
    audience: &str,
) -> Result<IssuedCredential, sea_orm::DbErr> {
    let id = Uuid::new_v4();
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let secret = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes);
    let plaintext = format!("mcp_{}.{}", id, secret);
    let secret_hash = hash_secret(hmac_key, &plaintext);
    let expires_at = Utc::now() + Duration::hours(CREDENTIAL_TTL_HOURS);
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"INSERT INTO mcp_credentials (id, user_id, secret_hash, audience, expires_at)
           VALUES ($1, $2, $3, $4, $5)"#,
        [
            id.into(),
            user_id.into(),
            secret_hash.into(),
            audience.into(),
            expires_at.into(),
        ],
    ))
    .await?;
    Ok(IssuedCredential {
        id,
        plaintext,
        audience: audience.to_string(),
        expires_at,
    })
}

pub async fn list_for_user(
    conn: &impl ConnectionTrait,
    user_id: &str,
) -> Result<Vec<CredentialRecord>, sea_orm::DbErr> {
    let rows = conn
        .query_all(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"SELECT id, user_id, audience, created_at, expires_at, revoked_at
               FROM mcp_credentials WHERE user_id = $1 ORDER BY created_at DESC"#,
            [user_id.into()],
        ))
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(CredentialRecord {
                id: row.try_get("", "id").ok()?,
                user_id: row.try_get("", "user_id").ok()?,
                audience: row.try_get("", "audience").ok()?,
                created_at: row.try_get("", "created_at").ok()?,
                expires_at: row.try_get("", "expires_at").ok()?,
                revoked_at: row.try_get("", "revoked_at").ok().flatten(),
            })
        })
        .collect())
}

pub async fn revoke(
    conn: &impl ConnectionTrait,
    user_id: &str,
    id: Uuid,
) -> Result<bool, sea_orm::DbErr> {
    let result = conn
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"UPDATE mcp_credentials SET revoked_at = NOW()
               WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL"#,
            [id.into(), user_id.into()],
        ))
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn verify(
    conn: &impl ConnectionTrait,
    hmac_key: &[u8],
    token: &str,
    expected_audience: &str,
) -> Result<String, VerifyError> {
    let (id, _) = parse_plaintext(token)?;
    let row = conn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"SELECT user_id, secret_hash, audience, expires_at, revoked_at
               FROM mcp_credentials WHERE id = $1"#,
            [Value::from(id)],
        ))
        .await
        .map_err(|_| VerifyError::Unknown)?
        .ok_or(VerifyError::Unknown)?;
    let stored_hash: String = row
        .try_get("", "secret_hash")
        .map_err(|_| VerifyError::Unknown)?;
    let stored_hash = hex::decode(stored_hash).map_err(|_| VerifyError::HashMismatch)?;
    let mut mac = HmacSha256::new_from_slice(hmac_key).expect("HMAC key");
    mac.update(token.as_bytes());
    mac.verify_slice(&stored_hash)
        .map_err(|_| VerifyError::HashMismatch)?;
    let audience: String = row
        .try_get("", "audience")
        .map_err(|_| VerifyError::Unknown)?;
    if audience != expected_audience {
        return Err(VerifyError::WrongAudience);
    }
    let expires_at: chrono::DateTime<Utc> = row
        .try_get("", "expires_at")
        .map_err(|_| VerifyError::Unknown)?;
    if expires_at <= Utc::now() {
        return Err(VerifyError::Expired);
    }
    let revoked_at: Option<chrono::DateTime<Utc>> = row
        .try_get("", "revoked_at")
        .map_err(|_| VerifyError::Unknown)?;
    if revoked_at.is_some() {
        return Err(VerifyError::Revoked);
    }
    row.try_get("", "user_id").map_err(|_| VerifyError::Unknown)
}

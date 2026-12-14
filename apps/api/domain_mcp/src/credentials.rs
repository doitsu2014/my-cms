use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sea_orm::{ConnectionTrait, DatabaseBackend, Statement, Value};
use sha2::Sha256;
use uuid::Uuid;

use crate::CREDENTIAL_TTL_HOURS;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct IssuedCredential {
    pub id: Uuid,
    pub plaintext: String,
    pub audience: String,
    pub expires_at: chrono::DateTime<Utc>,
}

impl std::fmt::Debug for IssuedCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedCredential")
            .field("id", &self.id)
            .field("plaintext", &"[REDACTED]")
            .field("audience", &self.audience)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct CredentialRecord {
    pub id: Uuid,
    pub user_id: String,
    pub audience: String,
    pub expires_at: chrono::DateTime<Utc>,
    pub revoked_at: Option<chrono::DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    Malformed,
    GoTrueJwt,
    Unknown,
    HashMismatch,
    Expired,
    Revoked,
    WrongAudience,
}

pub fn hmac_key_from_env() -> Result<Vec<u8>, String> {
    let key = std::env::var("MCP_CREDENTIAL_HMAC_KEY")
        .map_err(|_| "MCP_CREDENTIAL_HMAC_KEY must be set".to_string())?;
    if key.trim().is_empty() {
        return Err("MCP_CREDENTIAL_HMAC_KEY must not be empty".into());
    }
    if std::env::var("SUPABASE_JWT_SECRET").ok().as_deref() == Some(key.as_str()) {
        return Err("MCP_CREDENTIAL_HMAC_KEY must differ from SUPABASE_JWT_SECRET".into());
    }
    Ok(key.into_bytes())
}

pub fn hash_secret(key: &[u8], secret: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key");
    mac.update(secret.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn looks_like_jwt(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 3 && !token.starts_with("mcp_")
}

pub fn parse_plaintext(token: &str) -> Result<(Uuid, String), VerifyError> {
    if looks_like_jwt(token) {
        return Err(VerifyError::GoTrueJwt);
    }
    let rest = token.strip_prefix("mcp_").ok_or(VerifyError::Malformed)?;
    let (id_part, secret) = rest.split_once('.').ok_or(VerifyError::Malformed)?;
    let id = Uuid::parse_str(id_part).map_err(|_| VerifyError::Malformed)?;
    if secret.is_empty() {
        return Err(VerifyError::Malformed);
    }
    Ok((id, secret.to_string()))
}

pub async fn issue(
    conn: &impl ConnectionTrait,
    hmac_key: &[u8],
    user_id: &str,
    audience: &str,
) -> Result<IssuedCredential, sea_orm::DbErr> {
    let id = Uuid::new_v4();
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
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
            r#"SELECT id, user_id, audience, expires_at, revoked_at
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
    let stored_hash: String = row.try_get("", "secret_hash").map_err(|_| VerifyError::Unknown)?;
    let stored_hash = hex::decode(stored_hash).map_err(|_| VerifyError::HashMismatch)?;
    let mut mac = HmacSha256::new_from_slice(hmac_key).expect("HMAC key");
    mac.update(token.as_bytes());
    mac.verify_slice(&stored_hash).map_err(|_| VerifyError::HashMismatch)?;
    let audience: String = row.try_get("", "audience").map_err(|_| VerifyError::Unknown)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_verification_rejects_changed_secrets_and_malformed_hashes() {
        let key = b"test key";
        let hash = hex::decode(hash_secret(key, "credential")).unwrap();
        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(b"credential");
        assert!(mac.verify_slice(&hash).is_ok());
        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(b"changed");
        assert!(mac.verify_slice(&hash).is_err());
        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(b"credential");
        assert!(mac.verify_slice(&hash[..31]).is_err());
    }

    #[test]
    fn gotrue_jwt_shape_is_rejected() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig";
        assert_eq!(parse_plaintext(jwt), Err(VerifyError::GoTrueJwt));
    }

    #[test]
    fn malformed_token_rejected() {
        assert_eq!(parse_plaintext("not-a-token"), Err(VerifyError::Malformed));
    }

    #[test]
    fn issued_credential_debug_redacts_plaintext() {
        let issued = IssuedCredential {
            id: Uuid::nil(),
            plaintext: "mcp_00000000-0000-0000-0000-000000000000.secret-part".into(),
            audience: "https://cms.example/mcp".into(),
            expires_at: Utc::now(),
        };
        let shown = format!("{issued:?}");
        assert!(!shown.contains("secret-part"));
        assert!(!shown.contains("mcp_"));
        assert!(shown.contains("[REDACTED]"));
    }
}

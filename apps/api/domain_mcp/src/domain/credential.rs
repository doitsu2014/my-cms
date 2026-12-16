//! MCP credential format: token shape, hashing and parsing (no I/O).

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use uuid::Uuid;

pub(crate) type HmacSha256 = Hmac<Sha256>;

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
    pub created_at: chrono::DateTime<Utc>,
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

pub fn hash_secret(key: &[u8], secret: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key");
    mac.update(secret.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn parse_plaintext(token: &str) -> Result<(Uuid, String), VerifyError> {
    if domain_auth::looks_like_jwt(token) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden: stored MCP credential hashes must stay byte-identical across crate upgrades.
    /// Reference value computed independently with Python `hmac`/`hashlib`.
    #[test]
    fn hash_secret_matches_reference_vector() {
        assert_eq!(
            hash_secret(b"fixed-key-32-bytes..............", "secret"),
            "04465118e28b110dcfbc4b01bc7f096b11b10dfbfa79d9d2ebe91b1bf8b5a2bb"
        );
    }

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

//! Secret generation and keyed hashing for the authorization server.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use sha2::Sha256;

/// Distinguishes OAuth secret classes under the shared keyed hash.
#[derive(Clone, Copy, Debug)]
pub enum OAuthSecretPurpose {
    AuthorizationCode,
    AccessToken,
    RefreshToken,
    Transaction,
    CsrfNonce,
}

impl OAuthSecretPurpose {
    fn as_bytes(self) -> &'static [u8] {
        match self {
            Self::AuthorizationCode => b"authorization-code",
            Self::AccessToken => b"access-token",
            Self::RefreshToken => b"refresh-token",
            Self::Transaction => b"transaction",
            Self::CsrfNonce => b"csrf-nonce",
        }
    }
}

/// An AS-only HMAC key, kept separate from existing credential keys.
#[derive(Clone)]
pub struct OAuthSecretKey(Vec<u8>);

impl std::fmt::Debug for OAuthSecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OAuthSecretKey([REDACTED])")
    }
}

impl OAuthSecretKey {
    pub fn new(key: &[u8], legacy_key: &[u8], gotrue_key: &[u8]) -> Result<Self, &'static str> {
        if key.len() < 32 || key == legacy_key || key == gotrue_key {
            return Err("invalid or reused OAuth secret key");
        }
        Ok(Self(key.to_vec()))
    }

    pub fn hash(&self, purpose: OAuthSecretPurpose, secret: &str) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).expect("HMAC accepts any key size");
        mac.update(purpose.as_bytes());
        mac.update(&[0]);
        mac.update(secret.as_bytes());
        mac.finalize().into_bytes().into()
    }
}

/// Build the AS HMAC key from env. Fails if missing, short, or reused.
pub fn oauth_key_from_env() -> Result<OAuthSecretKey, &'static str> {
    let key = std::env::var("OAUTH_SECRET_KEY").map_err(|_| "missing OAUTH_SECRET_KEY")?;
    let legacy = std::env::var("MCP_CREDENTIAL_HMAC_KEY").unwrap_or_default();
    let gotrue = std::env::var("SUPABASE_JWT_SECRET").unwrap_or_default();
    OAuthSecretKey::new(key.as_bytes(), legacy.as_bytes(), gotrue.as_bytes())
}

/// Issuer must be HTTPS or loopback HTTP, and must not equal GoTrue `SUPABASE_URL`.
pub fn validate_oauth_issuer(issuer: &str, supabase_url: &str) -> Result<(), &'static str> {
    let issuer = issuer.trim_end_matches('/');
    let supabase = supabase_url.trim_end_matches('/');
    if issuer.eq_ignore_ascii_case(supabase) {
        return Err("OAUTH_ISSUER must not equal SUPABASE_URL");
    }
    let url = reqwest::Url::parse(issuer).map_err(|_| "OAUTH_ISSUER is not a valid URL")?;
    let host = url.host_str().unwrap_or("");
    let loopback = host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]";
    match url.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => Err("OAUTH_ISSUER must be HTTPS or loopback HTTP"),
    }
}

/// Generate 256 bits of OS-provided randomness, encoded without padding.
pub fn generate_secret() -> Result<String, rand::Error> {
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

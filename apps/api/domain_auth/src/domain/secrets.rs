//! Secret generation and keyed hashing for the authorization server.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, KeyInit, Mac};
use rand::{rngs::SysRng, TryRng};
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
pub fn generate_secret() -> Result<String, rand::rngs::SysError> {
    let mut bytes = [0u8; 32];
    SysRng.try_fill_bytes(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Golden: stored OAuth secret hashes must stay byte-identical across crate upgrades.
    /// Reference values computed independently with Python `hmac`/`hashlib`.
    #[test]
    fn oauth_secret_hash_matches_reference_vectors() {
        let key = OAuthSecretKey::new(&[7u8; 32], b"legacy", b"gotrue").unwrap();
        for (purpose, expected) in [
            (
                OAuthSecretPurpose::AuthorizationCode,
                "cdb7a8e8a62fd1f0ab5fb4dec9b3a438cf5d009c198c0c29e8f61dcf5f123a2c",
            ),
            (
                OAuthSecretPurpose::AccessToken,
                "67c38cfe6969b095b2bc15183cc81d77bc34cc997480ecf00a6b7431a60744b9",
            ),
            (
                OAuthSecretPurpose::RefreshToken,
                "470d2459ebb50ebe7c20417cd812718365226c93c4263fc6665f9149d8856921",
            ),
            (
                OAuthSecretPurpose::Transaction,
                "bc4aeb7d68d3125fd3e5cbc86e6c840556936baccd92f8fec3dc33772b824f18",
            ),
            (
                OAuthSecretPurpose::CsrfNonce,
                "b8bc1030235014f1ef1ee1e9b4521e10bfaf4580900cb4cb59382e1b92384827",
            ),
        ] {
            assert_eq!(hex(&key.hash(purpose, "s3cret")), expected, "{purpose:?}");
        }
    }

    #[test]
    fn generate_secret_is_32_random_bytes_url_safe_no_pad() {
        let a = generate_secret().unwrap();
        let b = generate_secret().unwrap();
        assert_eq!(a.len(), 43);
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
        assert_eq!(URL_SAFE_NO_PAD.decode(&a).unwrap().len(), 32);
        assert_ne!(a, b);
    }
}

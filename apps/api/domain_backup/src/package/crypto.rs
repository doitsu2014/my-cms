//! AES-256-GCM primitives for the backup package: master-key wrapping of a per-package data
//! key, per-entry sealing and the manifest tag. All AEAD calls go through `ring`.
//!
//! Sealed bytes are `nonce(12) || ciphertext || tag(16)`. Nonces are random per seal; with a
//! fresh random data key per package the 96-bit random-nonce bound is never approached.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    rand::{SecureRandom, SystemRandom},
};
use uuid::Uuid;

const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("invalid key")]
    InvalidKey,
    #[error("unknown key id")]
    UnknownKeyId,
    #[error("authentication failed")]
    AuthFailed,
    #[error("malformed input")]
    Malformed,
    #[error("random source failure")]
    Random,
}

/// The long-lived key that wraps each package's data key. Never serialized, never logged.
// ponytail: key bytes are not zeroized on drop (no unsafe, no zeroize dep); add `zeroize` if
// the threat model includes memory disclosure of the running process.
#[derive(Clone)]
pub struct MasterKey {
    key_id: String,
    bytes: [u8; KEY_LEN],
}

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterKey")
            .field("key_id", &self.key_id)
            .field("bytes", &"<redacted>")
            .finish()
    }
}

impl MasterKey {
    /// `b64` is standard base64 of exactly 32 bytes. `key_id` must be non-empty and must not
    /// contain `|` (it is part of the wrap AAD, which uses `|` as the separator).
    pub fn from_base64(key_id: &str, b64: &str) -> Result<Self, CryptoError> {
        if key_id.is_empty() || key_id.contains('|') {
            return Err(CryptoError::InvalidKey);
        }
        let raw = STANDARD
            .decode(b64.as_bytes())
            .map_err(|_| CryptoError::InvalidKey)?;
        let bytes: [u8; KEY_LEN] = raw.try_into().map_err(|_| CryptoError::InvalidKey)?;
        Ok(Self {
            key_id: key_id.to_owned(),
            bytes,
        })
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }
}

/// The fresh per-package key that encrypts entries and tags the manifest.
#[derive(Clone)]
pub struct DataKey([u8; KEY_LEN]);

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(<redacted>)")
    }
}

impl DataKey {
    pub fn generate() -> Result<Self, CryptoError> {
        let mut bytes = [0u8; KEY_LEN];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| CryptoError::Random)?;
        Ok(Self(bytes))
    }
}

fn aead_seal(key: &[u8; KEY_LEN], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let key =
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| CryptoError::InvalidKey)?);
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| CryptoError::Random)?;
    let mut out = Vec::with_capacity(NONCE_LEN + plaintext.len() + TAG_LEN);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plaintext);
    let mut tail = out.split_off(NONCE_LEN);
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(aad),
        &mut tail,
    )
    .map_err(|_| CryptoError::AuthFailed)?;
    out.append(&mut tail);
    Ok(out)
}

fn aead_open(key: &[u8; KEY_LEN], aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Malformed);
    }
    let key =
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| CryptoError::InvalidKey)?);
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| CryptoError::Malformed)?;
    let mut buf = body.to_vec();
    let plain_len = key
        .open_in_place(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| CryptoError::AuthFailed)?
        .len();
    buf.truncate(plain_len);
    Ok(buf)
}

fn wrap_aad(package_id: Uuid, key_id: &str) -> Vec<u8> {
    format!("{package_id}|{key_id}").into_bytes()
}

fn entry_aad(package_id: Uuid, entry: &str, plain_sha256_hex: &str) -> Vec<u8> {
    format!("{package_id}|{entry}|{plain_sha256_hex}").into_bytes()
}

/// Wraps `key` under the master key; returns base64 of `nonce || ct || tag`.
pub fn wrap_key(
    master: &MasterKey,
    package_id: Uuid,
    key: &DataKey,
) -> Result<String, CryptoError> {
    let sealed = aead_seal(&master.bytes, &wrap_aad(package_id, &master.key_id), &key.0)?;
    Ok(STANDARD.encode(sealed))
}

pub fn unwrap_key(
    master: &MasterKey,
    package_id: Uuid,
    key_id: &str,
    wrapped_b64: &str,
) -> Result<DataKey, CryptoError> {
    if key_id != master.key_id {
        return Err(CryptoError::UnknownKeyId);
    }
    let sealed = STANDARD
        .decode(wrapped_b64.as_bytes())
        .map_err(|_| CryptoError::Malformed)?;
    let raw = aead_open(&master.bytes, &wrap_aad(package_id, key_id), &sealed)?;
    let bytes: [u8; KEY_LEN] = raw.try_into().map_err(|_| CryptoError::Malformed)?;
    Ok(DataKey(bytes))
}

/// Seals one entry. The AAD binds package id, entry name and the plaintext digest.
// ponytail: each component is sealed in one shot and held in memory (<= 256 MiB); move to chunked STREAM framing when a component outgrows memory.
pub fn seal(
    key: &DataKey,
    package_id: Uuid,
    entry: &str,
    plain_sha256_hex: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    aead_seal(
        &key.0,
        &entry_aad(package_id, entry, plain_sha256_hex),
        plaintext,
    )
}

pub fn open(
    key: &DataKey,
    package_id: Uuid,
    entry: &str,
    plain_sha256_hex: &str,
    sealed: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    aead_open(
        &key.0,
        &entry_aad(package_id, entry, plain_sha256_hex),
        sealed,
    )
}

/// `nonce(12) || tag(16)`: GCM over an empty plaintext with the manifest bytes as AAD.
pub fn manifest_tag(key: &DataKey, manifest_bytes: &[u8]) -> Result<Vec<u8>, CryptoError> {
    aead_seal(&key.0, manifest_bytes, &[])
}

pub fn verify_manifest_tag(
    key: &DataKey,
    manifest_bytes: &[u8],
    tag: &[u8],
) -> Result<(), CryptoError> {
    aead_open(&key.0, manifest_bytes, tag).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const B64_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="; // 0..32

    fn master() -> MasterKey {
        MasterKey::from_base64("k1", B64_KEY).unwrap()
    }

    fn pid() -> Uuid {
        Uuid::from_u128(0x1234)
    }

    const SHA: &str = "aa";

    #[test]
    fn seal_open_round_trip() {
        let k = DataKey::generate().unwrap();
        for plain in [&b""[..], b"x", b"hello world", &[0u8; 4096]] {
            let sealed = seal(&k, pid(), "e", SHA, plain).unwrap();
            assert_eq!(sealed.len(), plain.len() + NONCE_LEN + TAG_LEN);
            assert_eq!(open(&k, pid(), "e", SHA, &sealed).unwrap(), plain);
        }
    }

    #[test]
    fn flipped_ciphertext_byte_fails() {
        let k = DataKey::generate().unwrap();
        let sealed = seal(&k, pid(), "e", SHA, b"payload").unwrap();
        // nonce, ciphertext and tag regions
        for i in [0, NONCE_LEN, sealed.len() - 1] {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert_eq!(
                open(&k, pid(), "e", SHA, &bad),
                Err(CryptoError::AuthFailed)
            );
        }
    }

    #[test]
    fn wrong_aad_fails() {
        let k = DataKey::generate().unwrap();
        let sealed = seal(&k, pid(), "e", SHA, b"payload").unwrap();
        let cases = [
            (pid(), "other", SHA),
            (Uuid::from_u128(9), "e", SHA),
            (pid(), "e", "bb"),
        ];
        for (p, e, s) in cases {
            assert_eq!(open(&k, p, e, s, &sealed), Err(CryptoError::AuthFailed));
        }
        let other = DataKey::generate().unwrap();
        assert_eq!(
            open(&other, pid(), "e", SHA, &sealed),
            Err(CryptoError::AuthFailed)
        );
    }

    #[test]
    fn truncated_input_is_malformed() {
        let k = DataKey::generate().unwrap();
        let sealed = seal(&k, pid(), "e", SHA, b"").unwrap();
        for len in [0, 1, NONCE_LEN, NONCE_LEN + TAG_LEN - 1] {
            assert_eq!(
                open(&k, pid(), "e", SHA, &sealed[..len]),
                Err(CryptoError::Malformed)
            );
        }
        // long enough to parse but cut: authentication fails instead
        let sealed = seal(&k, pid(), "e", SHA, b"0123456789").unwrap();
        assert_eq!(
            open(&k, pid(), "e", SHA, &sealed[..sealed.len() - 1]),
            Err(CryptoError::AuthFailed)
        );
    }

    #[test]
    fn nonces_are_unique_per_seal() {
        let k = DataKey::generate().unwrap();
        let a = seal(&k, pid(), "e", SHA, b"same").unwrap();
        let b = seal(&k, pid(), "e", SHA, b"same").unwrap();
        assert_ne!(a, b);
        assert_ne!(a[..NONCE_LEN], b[..NONCE_LEN]);
    }

    #[test]
    fn wrap_unwrap_round_trip_and_failures() {
        let m = master();
        let k = DataKey::generate().unwrap();
        let wrapped = wrap_key(&m, pid(), &k).unwrap();
        let back = unwrap_key(&m, pid(), "k1", &wrapped).unwrap();
        assert_eq!(back.0, k.0);

        assert_eq!(
            unwrap_key(&m, pid(), "k2", &wrapped).unwrap_err(),
            CryptoError::UnknownKeyId
        );
        // wrong master key under the same key id
        let other = MasterKey::from_base64("k1", &STANDARD.encode([7u8; 32])).unwrap();
        assert_eq!(
            unwrap_key(&other, pid(), "k1", &wrapped).unwrap_err(),
            CryptoError::AuthFailed
        );
        // wrong package id
        assert_eq!(
            unwrap_key(&m, Uuid::from_u128(5), "k1", &wrapped).unwrap_err(),
            CryptoError::AuthFailed
        );
        assert_eq!(
            unwrap_key(&m, pid(), "k1", "!!!not base64").unwrap_err(),
            CryptoError::Malformed
        );
    }

    #[test]
    fn manifest_tag_detects_edits() {
        let k = DataKey::generate().unwrap();
        let manifest = br#"{"format_version":1}"#;
        let tag = manifest_tag(&k, manifest).unwrap();
        assert_eq!(tag.len(), NONCE_LEN + TAG_LEN);
        verify_manifest_tag(&k, manifest, &tag).unwrap();
        assert_eq!(
            verify_manifest_tag(&k, br#"{"format_version":2}"#, &tag),
            Err(CryptoError::AuthFailed)
        );
        assert_eq!(
            verify_manifest_tag(&k, manifest, &tag[..5]),
            Err(CryptoError::Malformed)
        );
    }

    #[test]
    fn master_key_validation() {
        for (id, b64) in [
            ("", B64_KEY),
            ("a|b", B64_KEY),
            ("k", "AAEC"),
            ("k", "not base64!!"),
            ("k", ""),
        ] {
            assert_eq!(
                MasterKey::from_base64(id, b64).unwrap_err(),
                CryptoError::InvalidKey
            );
        }
    }

    #[test]
    fn debug_never_prints_key_material() {
        let m = master();
        let k = DataKey::generate().unwrap();
        let shown = format!("{m:?} {k:?}");
        assert!(!shown.contains(B64_KEY));
        assert!(!shown.contains("0, 1, 2"));
        assert!(!shown.contains(&format!("{:?}", k.0)));
        assert!(shown.contains("redacted"));
    }
}

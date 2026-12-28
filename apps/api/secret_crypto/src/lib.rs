//! Reusable authenticated-encryption facility for deployment-key-protected secrets.
//!
//! Sealed bytes are `nonce(12) || ciphertext || tag(16)` encoded as standard base64. Every seal
//! uses a fresh random nonce from the OS random source. The authenticated associated data binds
//! the algorithm version, key identifier and caller context, so tampering any of them fails
//! authentication. This crate is deliberately independent of `domain_backup`: it owns no
//! backup package format and never imports backup internals.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    rand::{SecureRandom, SystemRandom},
};

const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;
const MAX_KEY_ID_BYTES: usize = 128;
const MAX_KEY_FILE_BYTES: u64 = 4096;

/// Version of the sealing format. Recorded with every sealed secret and bound in the AAD.
pub const ALG_VERSION: u16 = 1;

/// Errors from key loading, sealing and opening. No variant contains secret material.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    /// The key material or key identifier is not acceptable.
    #[error("invalid key")]
    InvalidKey,
    /// The stored key identifier is not in the key ring.
    #[error("unknown key id")]
    UnknownKeyId,
    /// Authentication failed for the ciphertext, key, AAD, nonce or tag.
    #[error("authentication failed")]
    AuthFailed,
    /// The stored ciphertext is malformed, truncated or not valid base64.
    #[error("malformed input")]
    Malformed,
    /// The operating system random source failed.
    #[error("random source failure")]
    Random,
    /// The key file is missing or unreadable.
    #[error("key file unreadable")]
    KeyFileUnreadable,
    /// The key file is not a regular file or is a symlink.
    #[error("key file not a regular file")]
    KeyFileNotRegular,
    /// The key file permissions are not 0600 or 0400.
    #[error("key file permissions are too open")]
    KeyFileInsecureMode,
    /// The key file exceeds the bounded size.
    #[error("key file too large")]
    KeyFileTooLarge,
    /// The key file content is not base64 of exactly 32 bytes.
    #[error("invalid key file content")]
    InvalidKeyFile,
}

/// A 32-byte AES-256-GCM master key with its identifier. Never serialized or logged.
#[derive(Clone)]
pub struct MasterKey {
    key_id: String,
    bytes: [u8; KEY_LEN],
}

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterKey")
            .field("key_id", &"<redacted>")
            .field("bytes", &"<redacted>")
            .finish()
    }
}

fn validate_key_id(key_id: &str) -> Result<(), CryptoError> {
    let valid = !key_id.is_empty()
        && key_id.len() <= MAX_KEY_ID_BYTES
        && !key_id.contains('|')
        && !key_id.chars().any(char::is_control);
    if valid {
        Ok(())
    } else {
        Err(CryptoError::InvalidKey)
    }
}

impl MasterKey {
    /// Builds a key from standard base64 of exactly 32 bytes.
    pub fn from_base64(key_id: &str, b64: &str) -> Result<Self, CryptoError> {
        validate_key_id(key_id)?;
        let raw = STANDARD
            .decode(b64.trim().as_bytes())
            .map_err(|_| CryptoError::InvalidKey)?;
        let bytes: [u8; KEY_LEN] = raw.try_into().map_err(|_| CryptoError::InvalidKey)?;
        Ok(Self {
            key_id: key_id.to_owned(),
            bytes,
        })
    }

    /// The identifier stored alongside sealed values.
    pub fn key_id(&self) -> &str {
        &self.key_id
    }
}

/// A sealed secret record: authenticated ciphertext plus the key metadata needed to open it.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedSecret {
    /// Standard base64 of `nonce(12) || ciphertext || tag(16)`.
    pub ciphertext_base64: String,
    /// Identifier of the master key that sealed this value.
    pub key_id: String,
    /// Algorithm version; currently [`ALG_VERSION`].
    pub alg_version: u16,
}

impl std::fmt::Debug for SealedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedSecret")
            .field("ciphertext_base64", &"<redacted>")
            .field("key_id", &self.key_id)
            .field("alg_version", &self.alg_version)
            .finish()
    }
}

fn aad(alg_version: u16, key_id: &str, context: &str) -> Vec<u8> {
    // Length-prefixed so no concatenation of (key id, context) can collide with another pair.
    let mut out = Vec::with_capacity(11 + 2 + 4 + key_id.len() + 4 + context.len());
    out.extend_from_slice(b"secret_crypto");
    out.extend_from_slice(&alg_version.to_be_bytes());
    out.extend_from_slice(&(key_id.len() as u32).to_be_bytes());
    out.extend_from_slice(key_id.as_bytes());
    out.extend_from_slice(&(context.len() as u32).to_be_bytes());
    out.extend_from_slice(context.as_bytes());
    out
}

fn aead_key(bytes: &[u8; KEY_LEN]) -> Result<LessSafeKey, CryptoError> {
    let unbound = UnboundKey::new(&AES_256_GCM, bytes).map_err(|_| CryptoError::InvalidKey)?;
    Ok(LessSafeKey::new(unbound))
}

fn seal_bytes(key: &MasterKey, context: &str, plaintext: &[u8]) -> Result<String, CryptoError> {
    let aead = aead_key(&key.bytes)?;
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| CryptoError::Random)?;
    let mut out = Vec::with_capacity(NONCE_LEN + plaintext.len() + TAG_LEN);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plaintext);
    let mut body = out.split_off(NONCE_LEN);
    aead.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(aad(ALG_VERSION, &key.key_id, context)),
        &mut body,
    )
    .map_err(|_| CryptoError::AuthFailed)?;
    out.extend_from_slice(&body);
    Ok(STANDARD.encode(out))
}

fn open_bytes(
    key: &MasterKey,
    context: &str,
    alg_version: u16,
    ciphertext_base64: &str,
) -> Result<Vec<u8>, CryptoError> {
    if alg_version != ALG_VERSION {
        return Err(CryptoError::AuthFailed);
    }
    let sealed = STANDARD
        .decode(ciphertext_base64.as_bytes())
        .map_err(|_| CryptoError::Malformed)?;
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Malformed);
    }
    let aead = aead_key(&key.bytes)?;
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| CryptoError::Malformed)?;
    let mut buf = body.to_vec();
    let plain_len = aead
        .open_in_place(
            nonce,
            Aad::from(aad(alg_version, &key.key_id, context)),
            &mut buf,
        )
        .map_err(|_| CryptoError::AuthFailed)?
        .len();
    buf.truncate(plain_len);
    Ok(buf)
}

/// Seals `plaintext` under `key` with the caller context bound in the AAD.
pub fn seal(key: &MasterKey, context: &str, plaintext: &[u8]) -> Result<SealedSecret, CryptoError> {
    let ciphertext_base64 = seal_bytes(key, context, plaintext)?;
    Ok(SealedSecret {
        ciphertext_base64,
        key_id: key.key_id.clone(),
        alg_version: ALG_VERSION,
    })
}

/// Opens a sealed secret with `key`. The stored key id must match `key`.
pub fn open(key: &MasterKey, context: &str, sealed: &SealedSecret) -> Result<Vec<u8>, CryptoError> {
    if sealed.key_id != key.key_id {
        return Err(CryptoError::UnknownKeyId);
    }
    open_bytes(key, context, sealed.alg_version, &sealed.ciphertext_base64)
}

/// Loads a base64 32-byte key from a regular, private file.
///
/// On Unix the file must not be a symlink and must have mode 0600 or 0400. Files over 4 KiB are
/// rejected before reading. On every platform the content must decode to exactly 32 bytes.
pub fn load_key_file(key_id: &str, path: &Path) -> Result<MasterKey, CryptoError> {
    validate_key_id(key_id)?;
    let link_meta = std::fs::symlink_metadata(path).map_err(|_| CryptoError::KeyFileUnreadable)?;
    if link_meta.file_type().is_symlink() || !link_meta.file_type().is_file() {
        return Err(CryptoError::KeyFileNotRegular);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = link_meta.permissions().mode() & 0o777;
        if mode != 0o600 && mode != 0o400 {
            return Err(CryptoError::KeyFileInsecureMode);
        }
    }
    if link_meta.len() > MAX_KEY_FILE_BYTES {
        return Err(CryptoError::KeyFileTooLarge);
    }
    let content = std::fs::read_to_string(path).map_err(|_| CryptoError::KeyFileUnreadable)?;
    if content.len() as u64 > MAX_KEY_FILE_BYTES {
        return Err(CryptoError::KeyFileTooLarge);
    }
    MasterKey::from_base64(key_id, content.trim()).map_err(|_| CryptoError::InvalidKeyFile)
}

/// A bounded set of keys: one active key for sealing plus an optional previous key for opening
/// values sealed before rotation.
#[derive(Clone)]
pub struct KeyRing {
    active: MasterKey,
    previous: Option<MasterKey>,
}

impl std::fmt::Debug for KeyRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyRing")
            .field("active", &"<redacted>")
            .field("previous", &"<redacted>")
            .finish()
    }
}

impl KeyRing {
    /// Builds a ring from an active key and an optional previous key. Their ids must differ.
    pub fn new(active: MasterKey, previous: Option<MasterKey>) -> Result<Self, CryptoError> {
        if previous
            .as_ref()
            .is_some_and(|key| key.key_id == active.key_id)
        {
            return Err(CryptoError::InvalidKey);
        }
        Ok(Self { active, previous })
    }

    /// Identifier of the active key.
    pub fn active_key_id(&self) -> &str {
        &self.active.key_id
    }

    /// Whether `key_id` is the active key or the previous key.
    pub fn contains_key_id(&self, key_id: &str) -> bool {
        self.active.key_id == key_id
            || self
                .previous
                .as_ref()
                .is_some_and(|key| key.key_id == key_id)
    }

    /// Seals with the active key.
    pub fn seal(&self, context: &str, plaintext: &[u8]) -> Result<SealedSecret, CryptoError> {
        seal(&self.active, context, plaintext)
    }

    /// Opens with the key matching the stored key id (active or previous).
    pub fn open(&self, context: &str, sealed: &SealedSecret) -> Result<Vec<u8>, CryptoError> {
        let key = if sealed.key_id == self.active.key_id {
            &self.active
        } else if self
            .previous
            .as_ref()
            .is_some_and(|key| key.key_id == sealed.key_id)
        {
            self.previous.as_ref().expect("checked above")
        } else {
            return Err(CryptoError::UnknownKeyId);
        };
        open(key, context, sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A_B64: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="; // bytes 0..32
    const KEY_B_B64: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA="; // bytes 31..0

    fn key_a() -> MasterKey {
        MasterKey::from_base64("key-a", KEY_A_B64).expect("key a")
    }

    fn key_b() -> MasterKey {
        MasterKey::from_base64("key-b", KEY_B_B64).expect("key b")
    }

    #[test]
    fn seal_open_round_trip_for_bounded_sizes() {
        let key = key_a();
        for plain in [&b""[..], b"x", b"hello secret", &[7u8; 4096]] {
            let sealed = seal(&key, "context", plain).expect("seal");
            assert_eq!(sealed.key_id, "key-a");
            assert_eq!(sealed.alg_version, ALG_VERSION);
            assert_eq!(open(&key, "context", &sealed).expect("open"), plain);
        }
    }

    #[test]
    fn tampered_nonce_ciphertext_and_tag_fail_authentication() {
        let key = key_a();
        let plaintext = b"provider-key-value";
        let sealed = seal(&key, "ctx", plaintext).expect("seal");
        let raw = STANDARD
            .decode(sealed.ciphertext_base64.as_bytes())
            .expect("base64");
        for index in [0, NONCE_LEN, raw.len() - 1] {
            let mut bad = raw.clone();
            bad[index] ^= 1;
            let tampered = SealedSecret {
                ciphertext_base64: STANDARD.encode(bad),
                ..sealed.clone()
            };
            assert_eq!(
                open(&key, "ctx", &tampered),
                Err(CryptoError::AuthFailed),
                "index {index}"
            );
        }
    }

    #[test]
    fn wrong_context_key_and_algorithm_version_fail_without_plaintext() {
        let key = key_a();
        let sealed = seal(&key, "ctx-a", b"secret").expect("seal");
        assert_eq!(
            open(&key, "ctx-b", &sealed),
            Err(CryptoError::AuthFailed),
            "context is bound"
        );
        let same_id_other_bytes = MasterKey::from_base64("key-a", KEY_B_B64).expect("other bytes");
        assert_eq!(
            open(&same_id_other_bytes, "ctx-a", &sealed),
            Err(CryptoError::AuthFailed),
            "same key id with different bytes fails auth"
        );
        assert_eq!(
            open(
                &key,
                "ctx-a",
                &SealedSecret {
                    alg_version: 2,
                    ..sealed.clone()
                }
            ),
            Err(CryptoError::AuthFailed),
            "algorithm version is bound"
        );
    }

    #[test]
    fn key_id_is_bound_by_ring_selection_and_aad() {
        let ring = KeyRing::new(key_a(), Some(key_b())).expect("ring");
        let sealed = ring.seal("ctx", b"secret").expect("seal");
        assert_eq!(sealed.key_id, "key-a");
        assert_eq!(ring.open("ctx", &sealed).expect("open"), b"secret");

        let retagged = SealedSecret {
            key_id: "key-b".to_owned(),
            ..sealed.clone()
        };
        assert_eq!(
            ring.open("ctx", &retagged),
            Err(CryptoError::AuthFailed),
            "key id is in the AAD"
        );

        let unknown = SealedSecret {
            key_id: "key-x".to_owned(),
            ..sealed.clone()
        };
        assert_eq!(ring.open("ctx", &unknown), Err(CryptoError::UnknownKeyId));
    }

    #[test]
    fn key_ring_opens_values_sealed_under_previous_key() {
        let old = key_b();
        let old_sealed = seal(&old, "ctx", b"old secret").expect("seal old");
        let ring = KeyRing::new(key_a(), Some(key_b())).expect("ring");
        assert_eq!(
            ring.open("ctx", &old_sealed).expect("previous opens"),
            b"old secret"
        );
        let new_sealed = ring.seal("ctx", b"new secret").expect("seal new");
        assert_eq!(new_sealed.key_id, "key-a");
        let only_new = KeyRing::new(key_a(), None).expect("ring");
        assert_eq!(
            only_new.open("ctx", &old_sealed),
            Err(CryptoError::UnknownKeyId)
        );
    }

    #[test]
    fn key_ring_rejects_duplicate_key_ids() {
        assert_eq!(
            KeyRing::new(key_a(), Some(key_a())).expect_err("duplicate ids"),
            CryptoError::InvalidKey
        );
    }

    #[test]
    fn identical_plaintext_seals_with_unique_nonces() {
        let key = key_a();
        let first = seal(&key, "ctx", b"same").expect("seal");
        let second = seal(&key, "ctx", b"same").expect("seal");
        assert_ne!(first.ciphertext_base64, second.ciphertext_base64);
        let a = STANDARD
            .decode(first.ciphertext_base64.as_bytes())
            .expect("base64");
        let b = STANDARD
            .decode(second.ciphertext_base64.as_bytes())
            .expect("base64");
        assert_ne!(a[..NONCE_LEN], b[..NONCE_LEN]);
    }

    #[test]
    fn malformed_truncated_and_non_base64_input_is_rejected() {
        let key = key_a();
        let sealed = seal(&key, "ctx", b"").expect("seal");
        let raw = STANDARD
            .decode(sealed.ciphertext_base64.as_bytes())
            .expect("base64");
        for len in [0, 1, NONCE_LEN, NONCE_LEN + TAG_LEN - 1] {
            let truncated = SealedSecret {
                ciphertext_base64: STANDARD.encode(&raw[..len]),
                ..sealed.clone()
            };
            assert_eq!(open(&key, "ctx", &truncated), Err(CryptoError::Malformed));
        }
        let not_base64 = SealedSecret {
            ciphertext_base64: "not base64!".to_owned(),
            ..sealed.clone()
        };
        assert_eq!(open(&key, "ctx", &not_base64), Err(CryptoError::Malformed));
    }

    #[test]
    fn master_key_rejects_invalid_ids_and_lengths() {
        assert_eq!(
            MasterKey::from_base64("", KEY_A_B64).expect_err("empty id"),
            CryptoError::InvalidKey
        );
        assert_eq!(
            MasterKey::from_base64("bad|id", KEY_A_B64).expect_err("separator"),
            CryptoError::InvalidKey
        );
        assert_eq!(
            MasterKey::from_base64(&"a".repeat(129), KEY_A_B64).expect_err("too long"),
            CryptoError::InvalidKey
        );
        assert_eq!(
            MasterKey::from_base64("k", "AAAA").expect_err("short key"),
            CryptoError::InvalidKey
        );
        assert_eq!(
            MasterKey::from_base64("k", "not base64!").expect_err("bad base64"),
            CryptoError::InvalidKey
        );
    }

    fn write_key(path: &Path, content: &str, mode: u32) {
        std::fs::write(path, content).expect("write key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        }
        #[cfg(not(unix))]
        let _ = mode;
    }

    #[test]
    fn load_key_file_accepts_private_regular_key_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [0o600, 0o400] {
            let path = dir.path().join(format!("key-{mode:o}"));
            write_key(&path, &format!("{KEY_A_B64}\n"), mode);
            let key = load_key_file("key-a", &path).expect("load key");
            assert_eq!(key.key_id(), "key-a");
        }
    }

    #[cfg(unix)]
    #[test]
    fn load_key_file_rejects_loose_permissions_and_non_regular_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let loose = dir.path().join("loose");
        write_key(&loose, KEY_A_B64, 0o644);
        assert_eq!(
            load_key_file("key-a", &loose).expect_err("loose mode"),
            CryptoError::KeyFileInsecureMode
        );

        let missing = dir.path().join("missing");
        assert_eq!(
            load_key_file("key-a", &missing).expect_err("missing"),
            CryptoError::KeyFileUnreadable
        );
        assert_eq!(
            load_key_file("key-a", dir.path()).expect_err("directory"),
            CryptoError::KeyFileNotRegular
        );

        let target = dir.path().join("target");
        write_key(&target, KEY_A_B64, 0o600);
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        assert_eq!(
            load_key_file("key-a", &link).expect_err("symlink"),
            CryptoError::KeyFileNotRegular
        );
    }

    #[test]
    fn load_key_file_rejects_invalid_content_and_oversized_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let invalid = dir.path().join("invalid");
        write_key(&invalid, "not a key", 0o600);
        assert_eq!(
            load_key_file("key-a", &invalid).expect_err("invalid content"),
            CryptoError::InvalidKeyFile
        );

        let short = dir.path().join("short");
        write_key(&short, "AAAA", 0o600);
        assert_eq!(
            load_key_file("key-a", &short).expect_err("short key"),
            CryptoError::InvalidKeyFile
        );

        let large = dir.path().join("large");
        write_key(&large, &format!("{}{}", "A".repeat(5000), KEY_A_B64), 0o600);
        assert_eq!(
            load_key_file("key-a", &large).expect_err("too large"),
            CryptoError::KeyFileTooLarge
        );
    }

    #[test]
    fn debug_output_redacts_key_material_ciphertext_and_plaintext() {
        let key = key_a();
        let ring = KeyRing::new(key_a(), Some(key_b())).expect("ring");
        let plaintext = "super-secret-provider-key";
        let sealed = ring.seal("ctx", plaintext.as_bytes()).expect("seal");
        let key_debug = format!("{key:?}");
        let ring_debug = format!("{ring:?}");
        let sealed_debug = format!("{sealed:?}");
        for debug in [&key_debug, &ring_debug, &sealed_debug] {
            assert!(debug.contains("<redacted>"), "{debug}");
            assert!(!debug.contains(plaintext), "{debug}");
            assert!(!debug.contains(&sealed.ciphertext_base64), "{debug}");
            assert!(!debug.contains(KEY_A_B64), "{debug}");
        }
    }
}

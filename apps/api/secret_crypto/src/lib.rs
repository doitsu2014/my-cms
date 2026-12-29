//! Reusable authenticated-encryption facility for deployment-key-protected secrets.
//!
//! Sealed bytes are `nonce(12) || ciphertext || tag(16)` encoded as standard base64. Every seal
//! uses a fresh random nonce from the OS random source. The authenticated associated data binds
//! the algorithm version, key identifier and caller context, so tampering any of them fails
//! authentication. This crate is deliberately independent of `domain_backup`: it owns no
//! backup package format and never imports backup internals.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod settings;

use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    digest,
    rand::{SecureRandom, SystemRandom},
};

const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;
const MAX_KEY_ID_BYTES: usize = 128;
const MAX_KEY_FILE_BYTES: u64 = 4096;
/// Domain separator of the derived key id. Changing it changes the id of every deployed key.
const KEY_ID_DOMAIN: &[u8] = b"my-cms encryption key id v1\0";
const DERIVED_KEY_ID_PREFIX: &str = "cms-";
const DERIVED_KEY_ID_BYTES: usize = 8;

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
    /// Two keys in one ring have the same identifier but different bytes.
    #[error("key id used by two different keys")]
    KeyIdConflict,
    /// The key file does not exist.
    #[error("key file missing")]
    KeyFileMissing,
    /// The key file exists but cannot be read.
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
// ponytail: key bytes are not zeroized on drop (no unsafe, no zeroize dep); add `zeroize` if
// the threat model includes memory disclosure of the running process.
#[derive(Clone, Eq)]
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

/// Compares the key bytes without a data-dependent early exit.
impl PartialEq for MasterKey {
    fn eq(&self, other: &Self) -> bool {
        self.key_id == other.key_id && self.has_same_bytes(other)
    }
}

fn decode_key(b64: &str) -> Result<[u8; KEY_LEN], CryptoError> {
    STANDARD
        .decode(b64.trim().as_bytes())
        .map_err(|_| CryptoError::InvalidKey)?
        .try_into()
        .map_err(|_| CryptoError::InvalidKey)
}

/// A one-way fingerprint of the key bytes, so one id can never stand for two keys.
fn derived_key_id(bytes: &[u8; KEY_LEN]) -> String {
    let mut hasher = digest::Context::new(&digest::SHA256);
    hasher.update(KEY_ID_DOMAIN);
    hasher.update(bytes);
    hasher.finish().as_ref()[..DERIVED_KEY_ID_BYTES]
        .iter()
        .fold(DERIVED_KEY_ID_PREFIX.to_owned(), |id, byte| {
            format!("{id}{byte:02x}")
        })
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
        Ok(Self {
            key_id: key_id.to_owned(),
            bytes: decode_key(b64)?,
        })
    }

    /// Builds a key from standard base64 of exactly 32 bytes. Its identifier is `cms-` plus 16
    /// hex characters derived from the bytes; it is not secret and cannot be reversed.
    pub fn from_key_material(b64: &str) -> Result<Self, CryptoError> {
        let bytes = decode_key(b64)?;
        Ok(Self {
            key_id: derived_key_id(&bytes),
            bytes,
        })
    }

    /// The identifier stored alongside sealed values.
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// Lends the raw key to `domain_backup`, whose package format has its own AEAD framing.
    /// Never log, store or copy the result.
    pub fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }

    fn has_same_bytes(&self, other: &Self) -> bool {
        let difference = self
            .bytes
            .iter()
            .zip(&other.bytes)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b));
        std::hint::black_box(difference) == 0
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

/// Reads a bounded key file. It must be a regular file, not a symlink, and on Unix must have
/// mode 0600 or 0400. Files over 4 KiB are rejected before reading.
fn read_key_file(path: &Path) -> Result<String, CryptoError> {
    let link_meta = std::fs::symlink_metadata(path).map_err(|e| read_error(&e))?;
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
    let content = std::fs::read_to_string(path).map_err(|e| read_error(&e))?;
    if content.len() as u64 > MAX_KEY_FILE_BYTES {
        return Err(CryptoError::KeyFileTooLarge);
    }
    Ok(content)
}

fn read_error(error: &std::io::Error) -> CryptoError {
    match error.kind() {
        std::io::ErrorKind::NotFound => CryptoError::KeyFileMissing,
        // Not UTF-8, so it cannot be base64 either.
        std::io::ErrorKind::InvalidData => CryptoError::InvalidKeyFile,
        _ => CryptoError::KeyFileUnreadable,
    }
}

/// Loads a base64 32-byte key with a chosen id from a regular, private file.
pub fn load_key_file(key_id: &str, path: &Path) -> Result<MasterKey, CryptoError> {
    validate_key_id(key_id)?;
    MasterKey::from_base64(key_id, &read_key_file(path)?).map_err(|_| CryptoError::InvalidKeyFile)
}

/// Loads a base64 32-byte key from a regular, private file; its id is derived from its bytes.
pub fn load_key_material_file(path: &Path) -> Result<MasterKey, CryptoError> {
    MasterKey::from_key_material(&read_key_file(path)?).map_err(|_| CryptoError::InvalidKeyFile)
}

/// Keys that can only open existing data. An identifier stands for exactly one key.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct KeySet {
    keys: Vec<MasterKey>,
}

impl std::fmt::Debug for KeySet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeySet")
            .field("keys", &"<redacted>")
            .finish()
    }
}

impl KeySet {
    /// The same id with the same bytes is kept once; with other bytes it is `KeyIdConflict`.
    pub fn new(keys: impl IntoIterator<Item = MasterKey>) -> Result<Self, CryptoError> {
        let mut set = Self::default();
        for key in keys {
            set.insert(key)?;
        }
        Ok(set)
    }

    fn insert(&mut self, key: MasterKey) -> Result<(), CryptoError> {
        match self.get(&key.key_id) {
            None => {
                self.keys.push(key);
                Ok(())
            }
            Some(known) if known.has_same_bytes(&key) => Ok(()),
            Some(_) => Err(CryptoError::KeyIdConflict),
        }
    }

    /// The key with this identifier.
    pub fn get(&self, key_id: &str) -> Option<&MasterKey> {
        self.keys.iter().find(|key| key.key_id == key_id)
    }

    /// Opens with the key matching the stored key id.
    pub fn open(&self, context: &str, sealed: &SealedSecret) -> Result<Vec<u8>, CryptoError> {
        let key = self.get(&sealed.key_id).ok_or(CryptoError::UnknownKeyId)?;
        open(key, context, sealed)
    }
}

/// One active key that seals all new data, plus the keys that open data sealed before it.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyRing {
    active: MasterKey,
    /// Includes the active key.
    opening: KeySet,
}

impl std::fmt::Debug for KeyRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyRing")
            .field("active", &"<redacted>")
            .field("opening", &"<redacted>")
            .finish()
    }
}

impl KeyRing {
    /// Builds a ring from an active key and any number of read-only keys.
    pub fn new(
        active: MasterKey,
        read_only: impl IntoIterator<Item = MasterKey>,
    ) -> Result<Self, CryptoError> {
        let opening = KeySet::new(std::iter::once(active.clone()).chain(read_only))?;
        Ok(Self { active, opening })
    }

    /// The only key that may seal new data.
    pub fn active(&self) -> &MasterKey {
        &self.active
    }

    /// Every key that may open existing data, the active one included.
    pub fn opening_keys(&self) -> &KeySet {
        &self.opening
    }

    /// Identifier of the active key.
    pub fn active_key_id(&self) -> &str {
        &self.active.key_id
    }

    /// Whether data sealed under `key_id` can be opened.
    pub fn contains_key_id(&self, key_id: &str) -> bool {
        self.opening.get(key_id).is_some()
    }

    /// Seals with the active key.
    pub fn seal(&self, context: &str, plaintext: &[u8]) -> Result<SealedSecret, CryptoError> {
        seal(&self.active, context, plaintext)
    }

    /// Opens with the key matching the stored key id (active or read-only).
    pub fn open(&self, context: &str, sealed: &SealedSecret) -> Result<Vec<u8>, CryptoError> {
        self.opening.open(context, sealed)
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

    /// Vector computed outside this code:
    /// `{ printf 'my-cms encryption key id v1\0'; base64 -d <<<KEY_A_B64; } | openssl dgst -sha256`
    #[test]
    fn key_id_matches_known_vector() {
        let key = MasterKey::from_key_material(KEY_A_B64).expect("key");
        assert_eq!(key.key_id(), "cms-5403074f696d681c");
        assert_ne!(
            MasterKey::from_key_material(KEY_B_B64)
                .expect("key b")
                .key_id(),
            key.key_id()
        );
    }

    /// The previous image accepts 1 to 64 of letters, digits, `.`, `_`, `-`; going back needs it.
    #[test]
    fn key_id_is_valid_for_the_previous_image() {
        let id = MasterKey::from_key_material(KEY_B_B64)
            .expect("key")
            .key_id()
            .to_owned();
        assert_eq!(id.len(), 20);
        assert!(id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')));
        assert!(MasterKey::from_base64(&id, KEY_B_B64).is_ok());
    }

    #[test]
    fn key_material_must_be_base64_of_32_bytes() {
        for bad in ["", "not base64!", "AAAA"] {
            assert_eq!(
                MasterKey::from_key_material(bad).expect_err(bad),
                CryptoError::InvalidKey
            );
        }
    }

    #[test]
    fn same_id_same_bytes_is_kept_once() {
        let ring = KeyRing::new(key_a(), [key_a(), key_b(), key_b()]).expect("ring");
        assert_eq!(ring.opening.keys, [key_a(), key_b()]);
    }

    fn other_key_with_id_a() -> MasterKey {
        MasterKey::from_base64("key-a", KEY_B_B64).expect("other bytes")
    }

    #[test]
    fn same_id_other_bytes_is_a_conflict() {
        assert_eq!(
            KeySet::new([key_a(), other_key_with_id_a()]).expect_err("two read-only keys"),
            CryptoError::KeyIdConflict
        );
    }

    #[test]
    fn key_ring_rejects_duplicate_key_ids() {
        assert_eq!(
            KeyRing::new(key_a(), Some(other_key_with_id_a())).expect_err("active and previous"),
            CryptoError::KeyIdConflict
        );
    }

    #[test]
    fn read_only_key_opens_but_never_seals() {
        let old_sealed = seal(&key_b(), "ctx", b"old").expect("seal old");
        let ring = KeyRing::new(key_a(), [key_b()]).expect("ring");
        assert_eq!(ring.open("ctx", &old_sealed).expect("open"), b"old");
        assert_eq!(ring.seal("ctx", b"new").expect("seal").key_id, "key-a");
        assert_eq!(ring.active().key_id(), "key-a");
        assert_eq!(
            ring.opening_keys().get("key-b").expect("listed").key_id(),
            "key-b"
        );
    }

    #[test]
    fn debug_output_has_no_key_bytes() {
        let ring = KeyRing::new(key_a(), [key_b()]).expect("ring");
        let shown = format!("{:?} {:?} {:?}", ring, ring.opening_keys(), ring.active());
        for key in [key_a(), key_b()] {
            let hex: String = key.bytes.iter().map(|b| format!("{b:02x}")).collect();
            for secret in [format!("{:?}", key.bytes), hex, STANDARD.encode(key.bytes)] {
                assert!(!shown.contains(&secret), "{shown}");
            }
        }
        assert!(shown.contains("<redacted>"));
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
            CryptoError::KeyFileMissing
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

        let binary = dir.path().join("binary");
        write_key(&binary, "", 0o600);
        std::fs::write(&binary, [0xFF; 32]).expect("raw bytes");
        assert_eq!(
            load_key_material_file(&binary).expect_err("raw key bytes"),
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

//! Encrypted backup package, format version 1.
//!
//! One ZIP, every entry Stored (never compressed). Plaintext entries: `manifest.json`,
//! `manifest.tag`, `RESTORE.md`. Everything else is `nonce(12) || ciphertext || tag(16)`
//! under a fresh per-package data key that is itself wrapped by the master key and recorded
//! in the manifest. See `crypto` for the AAD bindings and `zip_safety` for the structural rules
//! enforced before any key is used.

pub mod crypto;
pub mod manifest;
pub mod zip_safety;

use crypto::{CryptoError, DataKey};
pub use manifest::{
    ComponentEntry, Counts, Encryption, FlaggedObject, Manifest, ManifestMeta, SourceInfo, Versions,
};
use secret_crypto::{KeyRing, KeySet};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::Path;
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};
pub use zip_safety::{inspect, Inspected, Limits, Reject};
use zip_safety::{is_safe_name, read_entry, MANIFEST_ENTRY, RESTORE_ENTRY, TAG_ENTRY};

/// `RESTORE.md`: fixed text shipped inside every package. Holds no secrets.
pub const RESTORE_MD: &str = "# Restoring this backup\n\
\n\
This archive is an encrypted backup package (format version 1).\n\
\n\
Restore it only through the admin UI at /admin/backup, or decrypt it offline with\n\
`my-cms-api backup decrypt <zip> <out-dir>`.\n\
\n\
The backup master key is required to read or restore this package. The key is not stored in\n\
this archive and cannot be recovered from it: without the master key (and its key id, recorded\n\
in manifest.json) the data is permanently unreadable.\n\
\n\
Do not edit, repack or recompress the archive; any change makes it fail verification.\n";

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("zip error")]
    Zip,
    #[error("io error")]
    Io,
    #[error("invalid manifest or component")]
    Manifest,
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn entry_options(len: u64) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o644)
        .large_file(len >= u64::from(u32::MAX))
}

pub struct PackageWriter<W: Write + Seek> {
    zip: ZipWriter<W>,
    package_id: Uuid,
    key: DataKey,
    key_id: String,
    wrapped_key: String,
    components: Vec<ComponentEntry>,
    used: HashSet<String>,
}

impl<W: Write + Seek> std::fmt::Debug for PackageWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackageWriter")
            .field("package_id", &self.package_id)
            .field("components", &self.components.len())
            .finish_non_exhaustive()
    }
}

impl<W: Write + Seek> PackageWriter<W> {
    /// Generates the package's data key and wraps it under the active key of the ring. Taking
    /// the ring, not a key, means that a read-only key can never encrypt a package.
    pub fn new(out: W, package_id: Uuid, keys: &KeyRing) -> Result<Self, PackageError> {
        let master = keys.active();
        let key = DataKey::generate()?;
        let wrapped_key = crypto::wrap_key(master, package_id, &key)?;
        Ok(Self {
            zip: ZipWriter::new(out),
            package_id,
            key,
            key_id: master.key_id().to_owned(),
            wrapped_key,
            components: Vec::new(),
            used: HashSet::new(),
        })
    }

    /// Seals `plaintext` and stores it as the Stored ZIP entry `entry`.
    pub fn add_component(
        &mut self,
        name: &str,
        entry: &str,
        plaintext: &[u8],
    ) -> Result<(), PackageError> {
        let reserved = matches!(entry, MANIFEST_ENTRY | TAG_ENTRY | RESTORE_ENTRY);
        if !manifest::COMPONENT_NAMES.contains(&name)
            || !is_safe_name(entry)
            || reserved
            || !self.used.insert(entry.to_lowercase())
        {
            return Err(PackageError::Manifest);
        }
        let plain_sha256 = sha256_hex(plaintext);
        // ponytail: each component is sealed in one shot and held in memory (<= 256 MiB); move to chunked STREAM framing when a component outgrows memory.
        let sealed = crypto::seal(&self.key, self.package_id, entry, &plain_sha256, plaintext)?;
        self.put(entry, &sealed)?;
        self.components.push(ComponentEntry {
            name: name.to_owned(),
            entry: entry.to_owned(),
            bytes: plaintext.len() as u64,
            plain_sha256,
            cipher_sha256: sha256_hex(&sealed),
        });
        Ok(())
    }

    fn put(&mut self, entry: &str, bytes: &[u8]) -> Result<(), PackageError> {
        self.zip
            .start_file(entry, entry_options(bytes.len() as u64))
            .map_err(|_| PackageError::Zip)?;
        self.zip.write_all(bytes).map_err(|_| PackageError::Io)
    }

    /// Writes `manifest.json`, `manifest.tag` and `RESTORE.md`, closes the ZIP and returns the
    /// underlying writer.
    pub fn finish(mut self, meta: ManifestMeta) -> Result<W, PackageError> {
        let manifest = Manifest {
            format_version: manifest::FORMAT_VERSION,
            package_id: self.package_id,
            created_at: meta.created_at,
            source: meta.source,
            versions: meta.versions,
            consistency: meta.consistency,
            encryption: Encryption {
                alg: manifest::ALG.to_owned(),
                key_id: self.key_id.clone(),
                wrapped_key: self.wrapped_key.clone(),
            },
            components: std::mem::take(&mut self.components),
            counts: meta.counts,
            flagged_objects: meta.flagged_objects,
        };
        let bytes = serde_json::to_vec(&manifest).map_err(|_| PackageError::Manifest)?;
        let tag = crypto::manifest_tag(&self.key, &bytes)?;
        self.put(MANIFEST_ENTRY, &bytes)?;
        self.put(TAG_ENTRY, &tag)?;
        self.put(RESTORE_ENTRY, RESTORE_MD.as_bytes())?;
        self.zip.finish().map_err(|_| PackageError::Zip)
    }
}

pub struct OpenedPackage<R: Read + Seek> {
    zip: ZipArchive<R>,
    manifest: Manifest,
    manifest_bytes: Vec<u8>,
    key: DataKey,
    index: HashMap<String, usize>,
}

impl<R: Read + Seek> std::fmt::Debug for OpenedPackage<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedPackage")
            .field("package_id", &self.manifest.package_id)
            .finish_non_exhaustive()
    }
}

/// Structural inspection, then key unwrap (`UnknownKeyId` when the manifest names a key that is
/// not loaded) and manifest-tag verification (`ChecksumMismatch` on any authentication failure).
pub fn open_package<R: Read + Seek>(
    file: R,
    keys: &KeySet,
    limits: &Limits,
) -> Result<OpenedPackage<R>, Reject> {
    let mut file = file;
    let inspected = inspect(&mut file, limits)?;
    file.rewind().map_err(|_| Reject::ZipCorrupt)?;
    let mut zip = ZipArchive::new(file).map_err(|_| Reject::ZipCorrupt)?;
    let index: HashMap<String, usize> = inspected
        .entries
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.clone(), i))
        .collect();
    let m = &inspected.manifest;
    let key = crypto::unwrap_key(
        keys,
        m.package_id,
        &m.encryption.key_id,
        &m.encryption.wrapped_key,
    )
    .map_err(|e| match e {
        CryptoError::UnknownKeyId => Reject::UnknownKeyId,
        CryptoError::AuthFailed => Reject::ChecksumMismatch,
        _ => Reject::ZipCorrupt,
    })?;
    let tag_idx = *index.get(TAG_ENTRY).ok_or(Reject::ManifestMissing)?;
    let tag = read_entry(&mut zip, tag_idx, Reject::ChecksumMismatch)?;
    crypto::verify_manifest_tag(&key, &inspected.manifest_bytes, &tag)
        .map_err(|_| Reject::ChecksumMismatch)?;
    Ok(OpenedPackage {
        zip,
        manifest: inspected.manifest,
        manifest_bytes: inspected.manifest_bytes,
        key,
        index,
    })
}

impl<R: Read + Seek> OpenedPackage<R> {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The exact `manifest.json` bytes as stored.
    pub fn manifest_bytes(&self) -> &[u8] {
        &self.manifest_bytes
    }

    /// Reads, checks `cipher_sha256`, decrypts and checks `plain_sha256` and `bytes`. Any
    /// mismatch or authentication failure is `ChecksumMismatch`.
    pub fn read_component(&mut self, c: &ComponentEntry) -> Result<Vec<u8>, Reject> {
        if !self.manifest.components.contains(c) {
            return Err(Reject::ZipCorrupt);
        }
        let idx = *self.index.get(&c.entry).ok_or(Reject::ZipCorrupt)?;
        let sealed = read_entry(&mut self.zip, idx, Reject::ChecksumMismatch)?;
        if sha256_hex(&sealed) != c.cipher_sha256 {
            return Err(Reject::ChecksumMismatch);
        }
        let plain = crypto::open(
            &self.key,
            self.manifest.package_id,
            &c.entry,
            &c.plain_sha256,
            &sealed,
        )
        .map_err(|_| Reject::ChecksumMismatch)?;
        if plain.len() as u64 != c.bytes || sha256_hex(&plain) != c.plain_sha256 {
            return Err(Reject::ChecksumMismatch);
        }
        Ok(plain)
    }

    /// Decrypts every declared component and discards the plaintext.
    pub fn verify_all(&mut self) -> Result<(), Reject> {
        for c in self.manifest.components.clone() {
            self.read_component(&c)?;
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DecryptError {
    #[error("rejected: {0}")]
    Reject(#[from] Reject),
    #[error(transparent)]
    Package(#[from] PackageError),
}

impl DecryptError {
    /// Stable, secret-free code safe to print.
    pub fn reason_code(&self) -> &'static str {
        match self {
            DecryptError::Reject(r) => r.reason_code(),
            DecryptError::Package(PackageError::Io) => "IO_ERROR",
            DecryptError::Package(_) => "INTERNAL_ERROR",
        }
    }
}

pub(crate) fn create_dir_private(path: &Path, recursive: bool) -> std::io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(recursive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path)
}

fn create_file_private(path: &Path) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        create_dir_private(parent, true)?;
    }
    create_file_private(path)?.write_all(bytes)
}

/// Offline decryption: verifies the whole package first, then writes `manifest.json` and each
/// plaintext component (entry name minus `.enc`) into the new directory `out_dir` (mode 0700,
/// files 0600). `out_dir` must not exist; its parent must. Nothing is executed or contacted.
pub fn decrypt_to_dir(
    zip_path: &Path,
    out_dir: &Path,
    keys: &KeySet,
    limits: &Limits,
) -> Result<(), DecryptError> {
    let file = File::open(zip_path).map_err(|_| PackageError::Io)?;
    let mut pkg = open_package(file, keys, limits)?;
    pkg.verify_all()?;
    decrypt_opened(&mut pkg, out_dir)
}

/// Writes the plaintext of an already opened (and verified) package into the new directory
/// `out_dir`, as `decrypt_to_dir` does. A partial tree is removed on failure.
pub fn decrypt_opened<R: Read + Seek>(
    pkg: &mut OpenedPackage<R>,
    out_dir: &Path,
) -> Result<(), DecryptError> {
    // Entry names are validated by `inspect`; derive the output names before touching disk.
    let mut outputs = Vec::new();
    for c in &pkg.manifest.components {
        let name = c.entry.strip_suffix(".enc").ok_or(Reject::UnsafePath)?;
        if !is_safe_name(name) || name == MANIFEST_ENTRY {
            return Err(Reject::UnsafePath.into());
        }
        outputs.push((c.clone(), name.to_owned()));
    }
    create_dir_private(out_dir, false).map_err(|_| PackageError::Io)?;
    let written = (|| -> Result<(), DecryptError> {
        write_private(&out_dir.join(MANIFEST_ENTRY), &pkg.manifest_bytes)
            .map_err(|_| PackageError::Io)?;
        for (c, name) in &outputs {
            let plain = pkg.read_component(c)?;
            write_private(&out_dir.join(name), &plain).map_err(|_| PackageError::Io)?;
        }
        Ok(())
    })();
    if written.is_err() {
        // Best effort: never leave a partial plaintext tree behind.
        let _ = fs::remove_dir_all(out_dir);
    }
    written
}

#[cfg(test)]
pub(crate) mod testkit {
    use super::*;
    use secret_crypto::MasterKey;
    use std::io::Cursor;

    pub const CANARY: &str = "CANARY-PLAINTEXT-7f3a9c";
    pub const MASTER_B64: &str = "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM="; // 32 x 0x03
    pub const KEY_ID: &str = "test-key-1";

    pub fn ring_of(key_id: &str, b64: &str) -> KeyRing {
        KeyRing::new(MasterKey::from_base64(key_id, b64).unwrap(), None).unwrap()
    }

    pub fn ring() -> KeyRing {
        ring_of(KEY_ID, MASTER_B64)
    }

    pub fn limits() -> Limits {
        Limits {
            max_entries: 64,
            max_entry_bytes: 64 << 20,
            max_total_bytes: 256 << 20,
        }
    }

    pub fn meta() -> ManifestMeta {
        ManifestMeta {
            created_at: "2026-12-01T00:00:00Z".parse().unwrap(),
            source: SourceInfo {
                instance_id: "inst-1".into(),
                label: "prod".into(),
                environment: "production".into(),
            },
            versions: Versions {
                pg_major: 17,
                pg_server_version: "17.2".into(),
                app_migrations: [("domain_seo".to_owned(), "m1".to_owned())].into(),
                auth_schema_version: "a1".into(),
                storage_migration: 3,
            },
            consistency: "quiesced".into(),
            counts: Counts {
                tables: [("posts".to_owned(), 2)].into(),
                auth_users: 1,
                storage_buckets: 1,
                storage_objects: 1,
            },
            flagged_objects: vec![FlaggedObject {
                bucket: "b".into(),
                name: "n".into(),
                reason: "too_large".into(),
            }],
        }
    }

    pub const PACKAGE_ID: Uuid = Uuid::from_u128(0xabcdef);

    pub fn components() -> Vec<(&'static str, &'static str, Vec<u8>)> {
        vec![
            (
                "database",
                "database.dump.enc",
                format!("PGDMP {CANARY} dump").into_bytes(),
            ),
            ("auth", "auth.dump.enc", b"auth dump bytes".to_vec()),
            ("storage_blob", "storage/blobs/0.enc", vec![0xAB; 5000]),
        ]
    }

    pub fn sample_package() -> Vec<u8> {
        sample_package_with(&ring())
    }

    pub fn sample_package_with(keys: &KeyRing) -> Vec<u8> {
        let mut w = PackageWriter::new(Cursor::new(Vec::new()), PACKAGE_ID, keys).unwrap();
        for (name, entry, data) in components() {
            w.add_component(name, entry, &data).unwrap();
        }
        w.finish(meta()).unwrap().into_inner()
    }

    /// A valid package of exactly `total` bytes, written to a temporary file that is deleted
    /// when it is closed. No blob is larger than 8 MiB, so little memory is needed.
    pub fn package_of_size(total: u64) -> File {
        const BLOB: u64 = 8 << 20;
        let digits = |n: u64| n.to_string().len() as u64;
        let build = |sizes: &[u64]| {
            let file = tempfile::tempfile().unwrap();
            let mut w = PackageWriter::new(file, PACKAGE_ID, &ring()).unwrap();
            for (i, size) in sizes.iter().enumerate() {
                let entry = format!("storage/blobs/{i:03}.enc");
                let data = vec![i as u8; *size as usize];
                w.add_component("storage_blob", &entry, &data).unwrap();
            }
            w.finish(meta()).unwrap()
        };
        // A blob of `n` bytes adds `n` bytes and its decimal length in the manifest; the rest
        // depends only on the number of blobs.
        for blobs in (1..=total.div_ceil(BLOB)).rev() {
            let mut sizes = vec![1; blobs as usize];
            let fixed = build(&sizes).metadata().unwrap().len() - 2 * blobs;
            sizes.fill(BLOB);
            let full = (blobs - 1) * (BLOB + digits(BLOB));
            let Some(rest) = total.checked_sub(fixed + full) else {
                continue;
            };
            let last = (1..=8).map(|d| rest.saturating_sub(d));
            let last = last.into_iter().find(|n| n + digits(*n) == rest);
            sizes[blobs as usize - 1] = last.expect("a size with this number of digits");
            let file = build(&sizes);
            assert_eq!(file.metadata().unwrap().len(), total);
            return file;
        }
        panic!("{total} bytes are too few for a package");
    }

    /// Hand-built ZIP of Stored entries `(name, data, unix mode)`; no manifest is added.
    pub fn raw_zip(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data, mode) in entries {
            let mut o = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            if let Some(m) = mode {
                o = o.unix_permissions(*m);
            }
            z.start_file(*name, o).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Re-writes `zip`, mapping each entry through `f` (`None` drops it) and appending `extra`.
    /// CRCs are recomputed, so only the payload semantics change.
    pub fn rewrite(
        zip: &[u8],
        mut f: impl FnMut(&str, Vec<u8>) -> Option<Vec<u8>>,
        extra: &[(&str, &[u8], Option<u32>)],
    ) -> Vec<u8> {
        let mut src = ZipArchive::new(Cursor::new(zip)).unwrap();
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let mut e = src.by_index(i).unwrap();
            let name = String::from_utf8(e.name_raw().to_vec()).unwrap();
            let mut data = Vec::new();
            e.read_to_end(&mut data).unwrap();
            if let Some(data) = f(&name, data) {
                out.start_file(&name, entry_options(0)).unwrap();
                out.write_all(&data).unwrap();
            }
        }
        for (name, data, mode) in extra {
            let mut o = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            if let Some(m) = mode {
                o = o.unix_permissions(*m);
            }
            out.start_file(*name, o).unwrap();
            out.write_all(data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    /// Replaces every occurrence of `from` with the equally long `to`.
    pub fn patch_all(zip: &mut [u8], from: &[u8], to: &[u8]) {
        assert_eq!(from.len(), to.len());
        let mut i = 0;
        let mut hits = 0;
        while i + from.len() <= zip.len() {
            if &zip[i..i + from.len()] == from {
                zip[i..i + from.len()].copy_from_slice(to);
                i += from.len();
                hits += 1;
            } else {
                i += 1;
            }
        }
        assert!(hits > 0, "pattern not found");
    }

    /// Writes `val` (u16 LE) at `off` after every occurrence of the record signature `sig`.
    pub fn patch_u16(zip: &mut [u8], sig: &[u8], off: usize, val: u16) {
        let mut hits = 0;
        for i in 0..zip.len().saturating_sub(sig.len()) {
            if &zip[i..i + sig.len()] == sig {
                zip[i + off..i + off + 2].copy_from_slice(&val.to_le_bytes());
                hits += 1;
            }
        }
        assert!(hits > 0, "signature not found");
    }

    pub fn replace(data: &[u8], from: &str, to: &str) -> Vec<u8> {
        let s = std::str::from_utf8(data).unwrap();
        assert!(s.contains(from), "{from} not in manifest");
        s.replace(from, to).into_bytes()
    }

    pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;
    use std::io::Cursor;

    /// Golden: NIST SHA-256 vector, lowercase hex (stored package digests must not change).
    #[test]
    fn sha256_hex_matches_the_nist_vector() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    fn open(zip: &[u8]) -> Result<OpenedPackage<Cursor<Vec<u8>>>, Reject> {
        open_package(Cursor::new(zip.to_vec()), ring().opening_keys(), &limits())
    }

    #[test]
    fn round_trip_reads_every_component() {
        let zip = sample_package();
        let mut pkg = open(&zip).unwrap();
        let comps = pkg.manifest().components.clone();
        assert_eq!(comps.len(), 3);
        for (c, (name, entry, data)) in comps.iter().zip(components()) {
            assert_eq!((c.name.as_str(), c.entry.as_str()), (name, entry));
            assert_eq!(c.bytes, data.len() as u64);
            assert_eq!(pkg.read_component(c).unwrap(), data);
        }
        pkg.verify_all().unwrap();
        let m = pkg.manifest();
        assert_eq!(m.format_version, 1);
        assert_eq!(m.package_id, PACKAGE_ID);
        assert_eq!(m.encryption.alg, "AES-256-GCM");
        assert_eq!(m.encryption.key_id, KEY_ID);
        assert!(!m.encryption.wrapped_key.is_empty());
        assert_eq!(m.counts.tables["posts"], 2);
        assert_eq!(m.flagged_objects.len(), 1);
    }

    #[test]
    fn entries_are_exactly_the_expected_set_and_all_stored() {
        let zip = sample_package();
        let got = inspect(Cursor::new(zip.clone()), &limits()).unwrap();
        let mut names: Vec<_> = got.entries.iter().map(|e| e.0.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "RESTORE.md",
                "auth.dump.enc",
                "database.dump.enc",
                "manifest.json",
                "manifest.tag",
                "storage/blobs/0.enc"
            ]
        );
        let mut a = ZipArchive::new(Cursor::new(zip)).unwrap();
        for i in 0..a.len() {
            let f = a.by_index_raw(i).unwrap();
            assert_eq!(f.compression(), CompressionMethod::Stored);
            assert_eq!(f.size(), f.compressed_size());
        }
    }

    #[test]
    fn zip_never_contains_plaintext_or_keys() {
        let zip = sample_package();
        assert!(!contains(&zip, CANARY.as_bytes()));
        assert!(!contains(&zip, &[0xAB; 64]));
        // master key: raw bytes and base64 text
        assert!(!contains(&zip, &[3u8; 32]));
        assert!(!contains(&zip, MASTER_B64.as_bytes()));
        // the data key is only present wrapped
        let pkg = open(&zip).unwrap();
        let m = pkg.manifest();
        let data_key = crypto::unwrap_key(
            ring().opening_keys(),
            m.package_id,
            KEY_ID,
            &m.encryption.wrapped_key,
        )
        .unwrap();
        let dk = format!("{data_key:?}");
        assert!(!dk.contains("0x"));
        let manifest = String::from_utf8(pkg.manifest_bytes().to_vec()).unwrap();
        assert!(manifest.contains("\"wrapped_key\"") && manifest.contains(KEY_ID));
        assert!(!manifest.contains(MASTER_B64));
        // the plaintext entries are the only readable ones
        assert!(contains(&zip, RESTORE_MD.as_bytes()));
        assert!(!RESTORE_MD.contains(MASTER_B64));
    }

    #[test]
    fn manifest_serialization_is_deterministic_and_field_ordered() {
        let zip = sample_package();
        let pkg = open(&zip).unwrap();
        let s = std::str::from_utf8(pkg.manifest_bytes()).unwrap();
        let order = [
            "format_version",
            "package_id",
            "created_at",
            "source",
            "versions",
            "consistency",
            "encryption",
            "components",
            "counts",
            "flagged_objects",
        ];
        let pos: Vec<_> = order
            .iter()
            .map(|k| s.find(&format!("\"{k}\":")).unwrap())
            .collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{s}");
    }

    #[test]
    fn unloaded_id_is_unknown_key_id() {
        let zip = sample_package();
        let other = ring_of("other-key", MASTER_B64);
        assert_eq!(
            open_package(Cursor::new(zip), other.opening_keys(), &limits()).unwrap_err(),
            Reject::UnknownKeyId
        );
    }

    #[test]
    fn same_id_other_bytes_is_checksum_mismatch() {
        let zip = sample_package();
        let wrong = ring_of(KEY_ID, "BAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQ=");
        assert_eq!(
            open_package(Cursor::new(zip), wrong.opening_keys(), &limits()).unwrap_err(),
            Reject::ChecksumMismatch
        );
    }

    /// `package-before-one-key.zip` was written by the code before the one-key change (commit
    /// 29868c1), under a throwaway key.
    const OLD_PACKAGE: &[u8] = include_bytes!("testdata/package-before-one-key.zip");
    const OLD_KEY_ID: &str = "old-backup-key";
    const OLD_KEY_B64: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=";

    fn old_and_new_ring() -> KeyRing {
        use secret_crypto::MasterKey;
        KeyRing::new(
            MasterKey::from_key_material(MASTER_B64).unwrap(),
            MasterKey::from_base64(OLD_KEY_ID, OLD_KEY_B64),
        )
        .unwrap()
    }

    #[test]
    fn package_made_by_the_old_format_still_opens() {
        let old_only = ring_of(OLD_KEY_ID, OLD_KEY_B64);
        for keys in [old_only, old_and_new_ring()] {
            let mut pkg =
                open_package(Cursor::new(OLD_PACKAGE), keys.opening_keys(), &limits()).unwrap();
            let entries = pkg.manifest().components.clone();
            for (entry, (_, _, data)) in entries.iter().zip(components()) {
                assert_eq!(pkg.read_component(entry).unwrap(), data);
            }
        }
    }

    #[test]
    fn old_and_new_packages_open_new_data_has_only_new_id() {
        let keys = old_and_new_ring();
        let new_package = sample_package_with(&keys);
        let opened = open_package(
            Cursor::new(new_package.clone()),
            keys.opening_keys(),
            &limits(),
        )
        .unwrap();
        assert_eq!(opened.manifest().encryption.key_id, keys.active_key_id());
        assert!(opened.manifest().encryption.key_id.starts_with("cms-"));
        assert!(!contains(&new_package, OLD_KEY_ID.as_bytes()));

        let old = open_package(Cursor::new(OLD_PACKAGE), keys.opening_keys(), &limits()).unwrap();
        assert_eq!(old.manifest().encryption.key_id, OLD_KEY_ID);
    }

    #[test]
    fn edited_manifest_field_fails_the_tag() {
        let zip = sample_package();
        let edits = [
            (
                "consistency",
                "\"consistency\":\"quiesced\"",
                "\"consistency\":\"racy\"",
            ),
            ("counts", "\"auth_users\":1", "\"auth_users\":2"),
            ("source", "\"label\":\"prod\"", "\"label\":\"evil\""),
        ];
        for (label, from, to) in edits {
            let edited = rewrite(
                &zip,
                |n, d| {
                    Some(if n == "manifest.json" {
                        replace(&d, from, to)
                    } else {
                        d
                    })
                },
                &[],
            );
            assert_eq!(
                open(&edited).unwrap_err(),
                Reject::ChecksumMismatch,
                "{label}"
            );
        }
    }

    #[test]
    fn tampered_ciphertext_fails_verification() {
        let zip = sample_package();
        for target in ["database.dump.enc", "storage/blobs/0.enc"] {
            for pos in [0usize, 12, 40] {
                let bad = rewrite(
                    &zip,
                    |n, mut d| {
                        if n == target {
                            d[pos] ^= 1;
                        }
                        Some(d)
                    },
                    &[],
                );
                let mut pkg = open(&bad).unwrap(); // structure and manifest are intact
                assert_eq!(
                    pkg.verify_all().unwrap_err(),
                    Reject::ChecksumMismatch,
                    "{target}@{pos}"
                );
            }
        }
    }

    #[test]
    fn raw_bit_flip_without_crc_fix_is_checksum_mismatch() {
        let mut zip = sample_package();
        let name_at = zip.windows(13).position(|w| w == b"auth.dump.enc").unwrap();
        let extra = u16::from_le_bytes([zip[name_at - 2], zip[name_at - 1]]) as usize;
        zip[name_at + 13 + extra + 20] ^= 1; // 20 bytes into the sealed payload
        let mut pkg = open(&zip).unwrap();
        assert_eq!(pkg.verify_all().unwrap_err(), Reject::ChecksumMismatch);
    }

    #[test]
    fn tampered_plain_sha_in_a_validly_tagged_manifest_fails() {
        let zip = sample_package();
        let pkg = open(&zip).unwrap();
        let m = pkg.manifest().clone();
        let key = crypto::unwrap_key(
            ring().opening_keys(),
            m.package_id,
            KEY_ID,
            &m.encryption.wrapped_key,
        )
        .unwrap();
        let good = &m.components[0].plain_sha256;
        let bad = "0".repeat(64);
        let forged = rewrite(
            &zip,
            |n, d| match n {
                "manifest.json" => Some(replace(&d, good, &bad)),
                "manifest.tag" => Some(Vec::new()), // replaced below
                _ => Some(d),
            },
            &[],
        );
        // re-tag the forged manifest with the real data key so only the sha differs
        let forged_manifest = {
            let mut a = ZipArchive::new(Cursor::new(forged.clone())).unwrap();
            let mut s = Vec::new();
            a.by_name("manifest.json")
                .unwrap()
                .read_to_end(&mut s)
                .unwrap();
            s
        };
        let tag = crypto::manifest_tag(&key, &forged_manifest).unwrap();
        let forged = rewrite(
            &forged,
            |n, d| Some(if n == "manifest.tag" { tag.clone() } else { d }),
            &[],
        );
        let mut pkg = open(&forged).unwrap();
        assert_eq!(pkg.verify_all().unwrap_err(), Reject::ChecksumMismatch);
    }

    #[test]
    fn tampered_cipher_sha_in_a_validly_tagged_manifest_fails() {
        let zip = sample_package();
        let pkg = open(&zip).unwrap();
        let m = pkg.manifest().clone();
        let key = crypto::unwrap_key(
            ring().opening_keys(),
            m.package_id,
            KEY_ID,
            &m.encryption.wrapped_key,
        )
        .unwrap();
        let good = m.components[1].cipher_sha256.clone();
        let manifest = replace(pkg.manifest_bytes(), &good, &"1".repeat(64));
        let tag = crypto::manifest_tag(&key, &manifest).unwrap();
        let forged = rewrite(
            &zip,
            |n, d| match n {
                "manifest.json" => Some(manifest.clone()),
                "manifest.tag" => Some(tag.clone()),
                _ => Some(d),
            },
            &[],
        );
        let mut pkg = open(&forged).unwrap();
        assert_eq!(pkg.verify_all().unwrap_err(), Reject::ChecksumMismatch);
    }

    #[test]
    fn writer_rejects_bad_components() {
        let mut w = PackageWriter::new(Cursor::new(Vec::new()), PACKAGE_ID, &ring()).unwrap();
        let bad = [
            ("weird", "x.enc"),
            ("database", "../x.enc"),
            ("database", "/x.enc"),
            ("database", "manifest.json"),
            ("database", "RESTORE.md"),
        ];
        for (n, e) in bad {
            assert!(
                matches!(w.add_component(n, e, b"x"), Err(PackageError::Manifest)),
                "{n} {e}"
            );
        }
        w.add_component("database", "d.enc", b"x").unwrap();
        assert!(matches!(
            w.add_component("auth", "D.enc", b"x"),
            Err(PackageError::Manifest)
        ));
    }

    #[test]
    fn empty_package_with_no_components_round_trips() {
        let w = PackageWriter::new(Cursor::new(Vec::new()), PACKAGE_ID, &ring()).unwrap();
        let zip = w.finish(meta()).unwrap().into_inner();
        let mut pkg = open(&zip).unwrap();
        assert!(pkg.manifest().components.is_empty());
        pkg.verify_all().unwrap();
    }

    #[test]
    fn read_component_rejects_foreign_descriptor() {
        let zip = sample_package();
        let mut pkg = open(&zip).unwrap();
        let mut c = pkg.manifest().components[0].clone();
        c.plain_sha256 = "0".repeat(64);
        assert_eq!(pkg.read_component(&c).unwrap_err(), Reject::ZipCorrupt);
    }

    #[cfg(unix)]
    #[test]
    fn decrypt_to_dir_writes_plaintext_with_private_modes() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let zip_path = tmp.path().join("b.zip");
        fs::write(&zip_path, sample_package()).unwrap();
        let out = tmp.path().join("out");
        decrypt_to_dir(&zip_path, &out, ring().opening_keys(), &limits()).unwrap();
        for (_, entry, data) in components() {
            let p = out.join(entry.strip_suffix(".enc").unwrap());
            assert_eq!(fs::read(&p).unwrap(), data);
            assert_eq!(
                fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(out.join("manifest.json").is_file());
        for d in [out.clone(), out.join("storage"), out.join("storage/blobs")] {
            assert_eq!(
                fs::metadata(&d).unwrap().permissions().mode() & 0o777,
                0o700,
                "{d:?}"
            );
        }
        // must not already exist
        let again = decrypt_to_dir(&zip_path, &out, ring().opening_keys(), &limits()).unwrap_err();
        assert_eq!(again.reason_code(), "IO_ERROR");
    }

    #[test]
    fn decrypt_to_dir_failure_creates_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let zip_path = tmp.path().join("b.zip");
        let mut bad = sample_package();
        let n = bad.len();
        bad.truncate(n / 2);
        fs::write(&zip_path, bad).unwrap();
        let out = tmp.path().join("out");
        let err = decrypt_to_dir(&zip_path, &out, ring().opening_keys(), &limits()).unwrap_err();
        assert_eq!(err.reason_code(), "ZIP_CORRUPT");
        assert!(!out.exists());
        let wrong = ring_of("nope", MASTER_B64);
        fs::write(&zip_path, sample_package()).unwrap();
        assert_eq!(
            decrypt_to_dir(&zip_path, &out, wrong.opening_keys(), &limits())
                .unwrap_err()
                .reason_code(),
            "UNKNOWN_KEY_ID"
        );
        assert!(!out.exists());
    }
}

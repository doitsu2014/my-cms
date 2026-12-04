//! Structural validation of an uploaded or on-disk backup ZIP, before any key is used.
//!
//! Every entry must be Stored (nothing is ever decompressed), have a plain relative name,
//! be declared by the manifest (except the three plaintext entries) and fit the limits.
//! Sizes come from the central directory and are also enforced while reading.

use super::manifest::{Manifest, ALG, COMPONENT_NAMES, FORMAT_VERSION};
use std::collections::HashSet;
use std::io::{Read, Seek};
use zip::{CompressionMethod, ZipArchive};

pub const MANIFEST_ENTRY: &str = "manifest.json";
pub const TAG_ENTRY: &str = "manifest.tag";
pub const RESTORE_ENTRY: &str = "RESTORE.md";

/// Bytes added to a plaintext by sealing: nonce(12) + tag(16).
pub(crate) const SEAL_OVERHEAD: u64 = 28;
const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;
const MAX_NAME_BYTES: usize = 512;
const S_IFMT: u32 = 0o170000;
const S_IFREG: u32 = 0o100000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    /// Sum of entry sizes.
    pub max_total_bytes: u64,
}

impl Limits {
    /// Limits for a package that fits one allocation of `max_bytes` and lists at most
    /// `max_objects` Storage objects (blobs) next to its fixed entries.
    pub fn for_budget(max_bytes: u64, max_objects: u64) -> Self {
        Self {
            max_entries: usize::try_from(max_objects)
                .unwrap_or(usize::MAX)
                .saturating_add(16),
            max_entry_bytes: max_bytes,
            max_total_bytes: max_bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    ZipCorrupt,
    ManifestMissing,
    UnsafePath,
    LimitExceeded,
    UnsupportedFormat,
    ChecksumMismatch,
    UnknownKeyId,
    IncompatibleTarget,
}

impl Reject {
    pub fn reason_code(self) -> &'static str {
        match self {
            Reject::ZipCorrupt => "ZIP_CORRUPT",
            Reject::ManifestMissing => "MANIFEST_MISSING",
            Reject::UnsafePath => "UNSAFE_PATH",
            Reject::LimitExceeded => "LIMIT_EXCEEDED",
            Reject::UnsupportedFormat => "UNSUPPORTED_FORMAT",
            Reject::ChecksumMismatch => "CHECKSUM_MISMATCH",
            Reject::UnknownKeyId => "UNKNOWN_KEY_ID",
            Reject::IncompatibleTarget => "INCOMPATIBLE_TARGET",
        }
    }
}

impl std::fmt::Display for Reject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason_code())
    }
}

impl std::error::Error for Reject {}

#[derive(Debug)]
pub struct Inspected {
    pub manifest: Manifest,
    /// Exact `manifest.json` bytes as stored (the manifest tag covers these).
    pub manifest_bytes: Vec<u8>,
    /// `(entry name, size)` in central-directory order.
    pub entries: Vec<(String, u64)>,
}

/// A plain relative path: no empty/`.`/`..` segment, no leading or trailing `/`, no
/// backslash, NUL, `:` or control character.
pub(crate) fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !name
            .chars()
            .any(|c| c == '\\' || c == ':' || c.is_control())
        && name
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn is_hex_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Reads entry `idx` fully, never more than its declared size. `on_crc` is the rejection for a
/// stored-data CRC failure (the only `InvalidData` error the reader raises).
pub(crate) fn read_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    idx: usize,
    on_crc: Reject,
) -> Result<Vec<u8>, Reject> {
    let mut file = zip.by_index(idx).map_err(|_| Reject::ZipCorrupt)?;
    let declared = file.size();
    let mut buf = Vec::new();
    // declared + 1 forces the reader to hit EOF, which triggers its CRC check.
    (&mut file)
        .take(declared.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidData {
                on_crc
            } else {
                Reject::ZipCorrupt
            }
        })?;
    if buf.len() as u64 != declared {
        return Err(Reject::ZipCorrupt);
    }
    Ok(buf)
}

pub fn inspect<R: Read + Seek>(file: R, limits: &Limits) -> Result<Inspected, Reject> {
    let mut zip = ZipArchive::new(file).map_err(|_| Reject::ZipCorrupt)?;
    if zip.offset() != 0 {
        return Err(Reject::ZipCorrupt);
    }
    if zip.has_duplicate_names() {
        return Err(Reject::UnsafePath);
    }
    if zip.len() > limits.max_entries {
        return Err(Reject::LimitExceeded);
    }

    let mut entries: Vec<(String, u64)> = Vec::with_capacity(zip.len());
    let mut folded = HashSet::with_capacity(zip.len());
    let (mut manifest_idx, mut tag_idx) = (None, None);
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|_| Reject::ZipCorrupt)?;
        let name = std::str::from_utf8(f.name_raw())
            .map_err(|_| Reject::UnsafePath)?
            .to_owned();
        if !is_safe_name(&name) {
            return Err(Reject::UnsafePath);
        }
        if let Some(mode) = f.unix_mode() {
            if mode & S_IFMT != 0 && mode & S_IFMT != S_IFREG {
                return Err(Reject::UnsafePath);
            }
        }
        if f.encrypted() || f.compression() != CompressionMethod::Stored {
            return Err(Reject::UnsupportedFormat);
        }
        if !folded.insert(name.to_lowercase()) {
            return Err(Reject::UnsafePath);
        }
        let size = f.size();
        if size != f.compressed_size() {
            return Err(Reject::ZipCorrupt);
        }
        total = total.saturating_add(size);
        if size > limits.max_entry_bytes || total > limits.max_total_bytes {
            return Err(Reject::LimitExceeded);
        }
        match name.as_str() {
            MANIFEST_ENTRY => manifest_idx = Some(i),
            TAG_ENTRY => tag_idx = Some(i),
            _ => {}
        }
        entries.push((name, size));
    }

    let (Some(manifest_idx), Some(_)) = (manifest_idx, tag_idx) else {
        return Err(Reject::ManifestMissing);
    };
    if entries[manifest_idx].1 > MAX_MANIFEST_BYTES {
        return Err(Reject::ZipCorrupt);
    }
    let manifest_bytes = read_entry(&mut zip, manifest_idx, Reject::ZipCorrupt)?;
    let version = serde_json::from_slice::<serde_json::Value>(&manifest_bytes)
        .map_err(|_| Reject::ZipCorrupt)?
        .get("format_version")
        .and_then(serde_json::Value::as_u64);
    match version {
        Some(v) if v == u64::from(FORMAT_VERSION) => {}
        Some(_) => return Err(Reject::UnsupportedFormat),
        None => return Err(Reject::ZipCorrupt),
    }
    let manifest: Manifest =
        serde_json::from_slice(&manifest_bytes).map_err(|_| Reject::ZipCorrupt)?;
    if manifest.encryption.alg != ALG {
        return Err(Reject::UnsupportedFormat);
    }

    check_components(&manifest, &entries)?;
    Ok(Inspected {
        manifest,
        manifest_bytes,
        entries,
    })
}

fn check_components(manifest: &Manifest, entries: &[(String, u64)]) -> Result<(), Reject> {
    let mut declared = HashSet::with_capacity(manifest.components.len());
    for c in &manifest.components {
        let size = entries.iter().find(|(n, _)| *n == c.entry).map(|(_, s)| *s);
        let well_formed = COMPONENT_NAMES.contains(&c.name.as_str())
            && is_hex_sha256(&c.plain_sha256)
            && is_hex_sha256(&c.cipher_sha256)
            && !matches!(c.entry.as_str(), MANIFEST_ENTRY | TAG_ENTRY | RESTORE_ENTRY)
            && declared.insert(c.entry.as_str());
        // A declared entry that is not in the ZIP, or whose size cannot match, is corruption.
        if !well_formed || size != c.bytes.checked_add(SEAL_OVERHEAD) {
            return Err(Reject::ZipCorrupt);
        }
    }
    for (name, _) in entries {
        let plaintext = matches!(name.as_str(), MANIFEST_ENTRY | TAG_ENTRY | RESTORE_ENTRY);
        if !plaintext && !declared.contains(name.as_str()) {
            return Err(Reject::UnsafePath);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;
    use std::io::Cursor;

    fn lim() -> Limits {
        limits()
    }

    fn inspect_bytes(b: &[u8], l: &Limits) -> Result<Inspected, Reject> {
        inspect(Cursor::new(b.to_vec()), l)
    }

    #[test]
    fn valid_package_is_accepted() {
        let zip = sample_package();
        let got = inspect_bytes(&zip, &lim()).unwrap();
        let names: Vec<_> = got.entries.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"manifest.json") && names.contains(&"database.dump.enc"));
        assert_eq!(got.manifest.components.len(), 3);
    }

    #[test]
    fn unsafe_names_are_rejected() {
        // Names are patched in after writing (same length) so the writer cannot sanitize them.
        let cases: [(&str, &[u8], &[u8]); 6] = [
            ("dotdot", b"x__x", b"../x"),
            ("absolute", b"_abs", b"/abs"),
            ("backslash", b"a_b", b"a\\b"),
            ("nul", b"a_b", b"a\0b"),
            ("drive", b"c_x", b"c:x"),
            ("control", b"a_b", b"a\nb"),
        ];
        for (label, written, patched) in cases {
            let name = std::str::from_utf8(written).unwrap();
            let mut zip = raw_zip(&[(name, b"data", None)]);
            patch_all(&mut zip, written, patched);
            assert_eq!(
                inspect_bytes(&zip, &lim()).unwrap_err(),
                Reject::UnsafePath,
                "{label}"
            );
        }
    }

    #[test]
    fn directory_entry_and_odd_segments_are_rejected() {
        for name in ["dir/", "a//b", "./a", "a/./b", "a/../b", "trailing/.."] {
            let zip = raw_zip(&[(name, b"", None)]);
            assert_eq!(
                inspect_bytes(&zip, &lim()).unwrap_err(),
                Reject::UnsafePath,
                "{name}"
            );
        }
    }

    #[test]
    fn symlink_and_special_modes_are_rejected() {
        for mode in [0o120777, 0o040755, 0o010644, 0o060644] {
            // the writer keeps only permission bits, so set the file type in the central
            // directory's external attributes (high 16 bits) directly
            let mut zip = raw_zip(&[("a.enc", b"target", Some(0o644))]);
            patch_u16(&mut zip, b"PK\x01\x02", 40, mode as u16);
            // Unix file modes are interpreted only when the central-directory creator OS is Unix.
            // The ZIP writer defaults to DOS on Windows, so mark the record as Unix-made too.
            patch_u16(&mut zip, b"PK\x01\x02", 4, (3 << 8) | 20);
            assert_eq!(
                inspect_bytes(&zip, &lim()).unwrap_err(),
                Reject::UnsafePath,
                "{mode:o}"
            );
        }
    }

    #[test]
    fn duplicate_and_case_colliding_names_are_rejected() {
        let mut dup = raw_zip(&[("a.enc", b"1", None), ("b.enc", b"2", None)]);
        patch_all(&mut dup, b"b.enc", b"a.enc");
        assert_eq!(inspect_bytes(&dup, &lim()).unwrap_err(), Reject::UnsafePath);

        let case = raw_zip(&[("A.enc", b"1", None), ("a.enc", b"2", None)]);
        assert_eq!(
            inspect_bytes(&case, &lim()).unwrap_err(),
            Reject::UnsafePath
        );
    }

    #[test]
    fn corrupt_and_empty_input_is_rejected() {
        let valid = sample_package();
        let mut garbage_tail = valid.clone();
        let n = garbage_tail.len();
        garbage_tail.truncate(n - 10);
        let mut prefixed = b"junk".to_vec();
        prefixed.extend_from_slice(&valid);
        for (label, bytes) in [
            ("empty", Vec::new()),
            ("garbage", vec![0x42; 1000]),
            ("truncated", garbage_tail),
            ("prefixed", prefixed),
        ] {
            assert_eq!(
                inspect_bytes(&bytes, &lim()).unwrap_err(),
                Reject::ZipCorrupt,
                "{label}"
            );
        }
    }

    #[test]
    fn missing_manifest_or_tag_is_rejected() {
        let only_restore = raw_zip(&[("RESTORE.md", b"hi", None)]);
        assert_eq!(
            inspect_bytes(&only_restore, &lim()).unwrap_err(),
            Reject::ManifestMissing
        );
        let valid = sample_package();
        for drop in ["manifest.json", "manifest.tag"] {
            let z = rewrite(&valid, |n, d| (n != drop).then_some(d), &[]);
            assert_eq!(
                inspect_bytes(&z, &lim()).unwrap_err(),
                Reject::ManifestMissing,
                "{drop}"
            );
        }
    }

    #[test]
    fn manifest_content_problems() {
        let valid = sample_package();
        let edit = |f: &dyn Fn(Vec<u8>) -> Vec<u8>| {
            rewrite(
                &valid,
                |n, d| Some(if n == "manifest.json" { f(d) } else { d }),
                &[],
            )
        };
        let cases: Vec<(&str, Vec<u8>, Reject)> = vec![
            (
                "version 99",
                edit(&|d| replace(&d, "\"format_version\":1", "\"format_version\":99")),
                Reject::UnsupportedFormat,
            ),
            (
                "version only",
                edit(&|_| br#"{"format_version":2,"future":true}"#.to_vec()),
                Reject::UnsupportedFormat,
            ),
            (
                "alg",
                edit(&|d| replace(&d, "AES-256-GCM", "AES-128-CBC")),
                Reject::UnsupportedFormat,
            ),
            ("not json", edit(&|_| b"nope".to_vec()), Reject::ZipCorrupt),
            ("no version", edit(&|_| b"{}".to_vec()), Reject::ZipCorrupt),
            (
                "bad schema",
                edit(&|_| br#"{"format_version":1}"#.to_vec()),
                Reject::ZipCorrupt,
            ),
            (
                "huge",
                edit(&|_| vec![b' '; 9 * 1024 * 1024]),
                Reject::ZipCorrupt,
            ),
            (
                "bad component name",
                edit(&|d| replace(&d, "\"database\"", "\"weird\"")),
                Reject::ZipCorrupt,
            ),
            (
                "bad sha",
                edit(&|d| replace(&d, "\"plain_sha256\":\"", "\"plain_sha256\":\"zz")),
                Reject::ZipCorrupt,
            ),
        ];
        for (label, zip, want) in cases {
            assert_eq!(
                inspect_bytes(
                    &zip,
                    &Limits {
                        max_entry_bytes: 16 << 20,
                        ..lim()
                    }
                )
                .unwrap_err(),
                want,
                "{label}"
            );
        }
    }

    #[test]
    fn undeclared_and_missing_entries_are_rejected() {
        let valid = sample_package();
        let extra = rewrite(&valid, |_, d| Some(d), &[("extra.enc", b"zzz", None)]);
        assert_eq!(
            inspect_bytes(&extra, &lim()).unwrap_err(),
            Reject::UnsafePath
        );
        let missing = rewrite(&valid, |n, d| (n != "database.dump.enc").then_some(d), &[]);
        assert_eq!(
            inspect_bytes(&missing, &lim()).unwrap_err(),
            Reject::ZipCorrupt
        );
        // wrong size for the declared plaintext length
        let resized = rewrite(
            &valid,
            |n, mut d| {
                if n == "database.dump.enc" {
                    d.push(0);
                }
                Some(d)
            },
            &[],
        );
        assert_eq!(
            inspect_bytes(&resized, &lim()).unwrap_err(),
            Reject::ZipCorrupt
        );
    }

    #[test]
    fn limits_are_enforced() {
        let zip = sample_package();
        let n = inspect_bytes(&zip, &lim()).unwrap().entries.len();
        let biggest = inspect_bytes(&zip, &lim())
            .unwrap()
            .entries
            .iter()
            .map(|e| e.1)
            .max()
            .unwrap();
        let total: u64 = inspect_bytes(&zip, &lim())
            .unwrap()
            .entries
            .iter()
            .map(|e| e.1)
            .sum();
        let cases = [
            (
                "too many entries",
                Limits {
                    max_entries: n - 1,
                    ..lim()
                },
            ),
            (
                "entry too big",
                Limits {
                    max_entry_bytes: biggest - 1,
                    ..lim()
                },
            ),
            (
                "total too big",
                Limits {
                    max_total_bytes: total - 1,
                    ..lim()
                },
            ),
        ];
        for (label, l) in cases {
            assert_eq!(
                inspect_bytes(&zip, &l).unwrap_err(),
                Reject::LimitExceeded,
                "{label}"
            );
        }
        let exact = Limits {
            max_entries: n,
            max_entry_bytes: biggest,
            max_total_bytes: total,
        };
        inspect_bytes(&zip, &exact).unwrap();
    }

    #[test]
    fn deflate_and_encrypted_entries_are_rejected() {
        let valid = sample_package();
        // method field: local header +8, central +10; flags: local +6, central +8
        let mut deflate = valid.clone();
        patch_u16(&mut deflate, b"PK\x03\x04", 8, 8);
        patch_u16(&mut deflate, b"PK\x01\x02", 10, 8);
        assert_eq!(
            inspect_bytes(&deflate, &lim()).unwrap_err(),
            Reject::UnsupportedFormat
        );

        let mut encrypted = valid;
        patch_u16(&mut encrypted, b"PK\x03\x04", 6, 1);
        patch_u16(&mut encrypted, b"PK\x01\x02", 8, 1);
        assert_eq!(
            inspect_bytes(&encrypted, &lim()).unwrap_err(),
            Reject::UnsupportedFormat
        );
    }

    #[test]
    fn reason_codes_are_stable() {
        let all = [
            (Reject::ZipCorrupt, "ZIP_CORRUPT"),
            (Reject::ManifestMissing, "MANIFEST_MISSING"),
            (Reject::UnsafePath, "UNSAFE_PATH"),
            (Reject::LimitExceeded, "LIMIT_EXCEEDED"),
            (Reject::UnsupportedFormat, "UNSUPPORTED_FORMAT"),
            (Reject::ChecksumMismatch, "CHECKSUM_MISMATCH"),
            (Reject::UnknownKeyId, "UNKNOWN_KEY_ID"),
            (Reject::IncompatibleTarget, "INCOMPATIBLE_TARGET"),
        ];
        for (r, code) in all {
            assert_eq!(r.reason_code(), code);
        }
    }
}

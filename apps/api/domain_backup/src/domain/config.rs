//! Backup configuration, bounds validation, transport and instance allowlist. F-01, F-39, R1, R2.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use secret_crypto::settings::{load_key_ring, KeySettingsError, LegacyKeySettings};
use secret_crypto::KeyRing;
use serde::Deserialize;

use super::instance::{Environment, InstanceDef, InstanceSecrets, Secret};

const ESCALATION_OWNER: &str = "project_owner";
const DEFAULT_INSTANCES_FILE: &str = "/run/secrets/backup_instances";
/// Transition only: the backup key from before `CMS_ENCRYPTION_KEY_FILE`. Opens old packages.
pub const LEGACY_KEY_SETTINGS: &[LegacyKeySettings] = &[LegacyKeySettings {
    id: "BACKUP_ENCRYPTION_KEY_ID",
    file: "BACKUP_ENCRYPTION_KEY_FILE",
    default_file: Some("/run/secrets/backup_encryption_key"),
}];
const MIB: u64 = 1024 * 1024;
/// DB ceiling `backup_allocations_bytes_check` (`bytes_reserved <= 268435456`).
pub const ALLOC_CEILING_BYTES: u64 = 256 * MIB;

/// Closed set of reasons backup is disabled. Secret-free: a key problem carries only the setting
/// name and a fixed code, for the start log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledReason {
    NotConfigured,
    InvalidConfig,
    /// Everything else is valid, but an encryption key cannot be used.
    KeyUnavailable(KeySettingsError),
}

impl DisabledReason {
    /// Wire spelling: NOT_CONFIGURED | INVALID_CONFIG | KEY_UNAVAILABLE.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotConfigured => "NOT_CONFIGURED",
            Self::InvalidConfig => "INVALID_CONFIG",
            Self::KeyUnavailable(_) => "KEY_UNAVAILABLE",
        }
    }
}

/// How requests reach the API. `Loopback`: the process binds 127.0.0.0/8 or ::1 and the
/// `Host` header must be a loopback name with the port. `Proxied`: any other bind; a trusted
/// proxy must set `Host` (checked against the allowlist) and `X-Forwarded-Proto: https` (R1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Loopback,
    Proxied,
}

/// Owner-approved bounds CFG-05..CFG-15 (Q-05). Most keys accept only the default; the job
/// deadline and the two byte limits are settable inside a finite range (R2, G4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupBounds {
    staging_expiry_secs: u64,
    orphan_grace_secs: u64,
    sweep_interval_secs: u64,
    cleanup_max_attempts: u32,
    cleanup_backoff_secs: u64,
    job_deadline_secs: u64,
    max_concurrent_jobs: u32,
    alloc_max_bytes: u64,
    total_max_bytes: u64,
    retention_days: u32,
    escalation_owner: String,
}

impl Default for BackupBounds {
    fn default() -> Self {
        Self {
            staging_expiry_secs: 24 * 60 * 60,
            orphan_grace_secs: 60 * 60,
            sweep_interval_secs: 15 * 60,
            cleanup_max_attempts: 3,
            cleanup_backoff_secs: 60,
            job_deadline_secs: 10 * 60,
            max_concurrent_jobs: 1,
            alloc_max_bytes: ALLOC_CEILING_BYTES,
            total_max_bytes: 1024 * MIB,
            retention_days: 30,
            escalation_owner: ESCALATION_OWNER.to_string(),
        }
    }
}

/// Validated, enabled configuration. Fields are private: `load` is the only constructor.
///
/// `storage_root` is checked by `load` for shape, links and privacy but not against the
/// forbidden (static assets / web build) paths; consumers must call `validate_storage_root`
/// with those paths before first use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupConfig {
    instances: Vec<InstanceDef>,
    encryption_keys: KeyRing,
    storage_root: PathBuf,
    bounds: BackupBounds,
    allowed_origins: Vec<String>,
    allowed_hosts: Vec<String>,
    transport: Transport,
    request_timeout_secs: u64,
    max_header_bytes: u64,
    max_storage_objects: u64,
    upload_timeout_secs: u64,
}

/// Outcome of loading configuration. Never an error: the CMS must still start.
// The tests pattern-match `Enabled(cfg)` by value, so boxing the variant would break them.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupConfigState {
    Disabled { reason: DisabledReason },
    Enabled(BackupConfig),
}

impl BackupBounds {
    pub fn staging_expiry_secs(&self) -> u64 {
        self.staging_expiry_secs
    }
    pub fn orphan_grace_secs(&self) -> u64 {
        self.orphan_grace_secs
    }
    pub fn sweep_interval_secs(&self) -> u64 {
        self.sweep_interval_secs
    }
    pub fn cleanup_max_attempts(&self) -> u32 {
        self.cleanup_max_attempts
    }
    pub fn cleanup_backoff_secs(&self) -> u64 {
        self.cleanup_backoff_secs
    }
    pub fn job_deadline_secs(&self) -> u64 {
        self.job_deadline_secs
    }
    pub fn max_concurrent_jobs(&self) -> u32 {
        self.max_concurrent_jobs
    }
    pub fn alloc_max_bytes(&self) -> u64 {
        self.alloc_max_bytes
    }
    pub fn total_max_bytes(&self) -> u64 {
        self.total_max_bytes
    }
    pub fn retention_days(&self) -> u32 {
        self.retention_days
    }
    pub fn escalation_owner(&self) -> &str {
        &self.escalation_owner
    }
}

impl BackupConfig {
    /// Ids of every allowlisted instance.
    pub fn instance_ids(&self) -> Vec<String> {
        self.instances.iter().map(|i| i.id.clone()).collect()
    }

    pub fn instances(&self) -> &[InstanceDef] {
        &self.instances
    }
    /// The active key encrypts new packages; the others only open old ones.
    pub fn encryption_keys(&self) -> &KeyRing {
        &self.encryption_keys
    }
    pub fn storage_root(&self) -> &Path {
        &self.storage_root
    }
    pub fn bounds(&self) -> &BackupBounds {
        &self.bounds
    }
    pub fn allowed_origins(&self) -> &[String] {
        &self.allowed_origins
    }
    pub fn allowed_hosts(&self) -> &[String] {
        &self.allowed_hosts
    }
    pub fn transport(&self) -> Transport {
        self.transport
    }
    pub fn request_timeout_secs(&self) -> u64 {
        self.request_timeout_secs
    }
    pub fn max_header_bytes(&self) -> u64 {
        self.max_header_bytes
    }
    pub fn max_storage_objects(&self) -> u64 {
        self.max_storage_objects
    }
    pub fn upload_timeout_secs(&self) -> u64 {
        self.upload_timeout_secs
    }
}

impl BackupConfigState {
    /// Closed-set wire value of the disabled reason; `None` when enabled (JSON null).
    pub fn disabled_reason(&self) -> Option<&'static str> {
        match self {
            Self::Disabled { reason } => Some(reason.as_str()),
            Self::Enabled(_) => None,
        }
    }
}

/// Parse a canonical unsigned decimal: ASCII digits only, no sign, padding or leading zero.
fn parse_canonical<T: std::str::FromStr>(value: &str) -> Option<T> {
    let canonical = !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && (value == "0" || !value.starts_with('0'));
    if canonical {
        value.parse().ok()
    } else {
        None
    }
}

/// An optional bound key: absent means the default; present must spell the default exactly.
fn bound_matches_default<T>(value: Option<String>, default: T) -> bool
where
    T: std::str::FromStr + PartialEq,
{
    match value {
        None => true,
        Some(v) => parse_canonical::<T>(&v).is_some_and(|n| n == default),
    }
}

/// An optional numeric key with a finite inclusive range: absent means the default.
fn ranged(
    value: Option<String>,
    default: u64,
    range: std::ops::RangeInclusive<u64>,
) -> Option<u64> {
    match value {
        None => Some(default),
        Some(v) => parse_canonical::<u64>(&v).filter(|n| range.contains(n)),
    }
}

/// A required, non-zero canonical number (CFG-17, CFG-18).
fn required_positive(value: Option<String>) -> Option<u64> {
    value
        .and_then(|v| parse_canonical::<u64>(&v))
        .filter(|n| *n > 0)
}

/// A required value: non-empty and without leading or trailing whitespace.
fn required_text(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.is_empty() && v.trim() == v)
}

fn is_valid_host_name(host: &str) -> bool {
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// One exact origin: `http(s)://host[:port]`, no path, wildcard or whitespace; port 1..=65535 (CFG-16).
fn is_valid_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    // Bracketed IPv6 origins are out of scope for U1.
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let port_ok = port.is_none_or(|p| parse_canonical::<u16>(p).is_some_and(|n| n > 0));
    is_valid_host_name(host) && port_ok
}

fn parse_origins(value: Option<String>) -> Option<Vec<String>> {
    let origins: Vec<String> = value?.split(',').map(str::to_string).collect();
    origins
        .iter()
        .all(|o| is_valid_origin(o))
        .then_some(origins)
}

/// One allowed `Host` value: `name` or `name:port`, no scheme, path or wildcard.
fn is_valid_allowed_host(entry: &str) -> bool {
    let (host, port) = match entry.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (entry, None),
    };
    is_valid_host_name(host)
        && port.is_none_or(|p| parse_canonical::<u16>(p).is_some_and(|n| n > 0))
}

/// Comma-separated allowed hosts; absent or empty gives an empty list.
fn parse_allowed_hosts(value: Option<String>) -> Option<Vec<String>> {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return Some(Vec::new());
    };
    let hosts: Vec<String> = value.split(',').map(|h| h.to_ascii_lowercase()).collect();
    hosts
        .iter()
        .all(|h| is_valid_allowed_host(h))
        .then_some(hosts)
}

/// Identifier-safe: instance ids and schema names reach file names, SQL identifiers and argv.
fn is_slug(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && !value.starts_with(['-', '_'])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstanceEntry {
    id: String,
    label: String,
    environment: Environment,
    db_url: String,
    storage_url: String,
    service_role_key: String,
    app_schemas: Vec<String>,
}

fn instance_from_entry(entry: InstanceEntry) -> Option<InstanceDef> {
    let db_ok = (entry.db_url.starts_with("postgres://")
        || entry.db_url.starts_with("postgresql://"))
        && entry.db_url.trim() == entry.db_url;
    let storage_ok = (entry.storage_url.starts_with("https://")
        || (entry.environment == Environment::Local && entry.storage_url.starts_with("http://")))
        && entry.storage_url.trim() == entry.storage_url
        && !entry.storage_url.ends_with('/');
    let tls_ok = entry.environment == Environment::Local
        || entry.db_url.contains("sslmode=require")
        || entry.db_url.contains("sslmode=verify-full");
    let schemas_ok = !entry.app_schemas.is_empty()
        && entry.app_schemas.iter().all(|s| is_slug(s, 63))
        && !entry.app_schemas.iter().any(|s| {
            matches!(
                s.as_str(),
                "auth" | "storage" | "pg_catalog" | "information_schema"
            )
        });
    let ok = is_slug(&entry.id, 64)
        && !entry.label.is_empty()
        && entry.label.trim() == entry.label
        && entry.label.len() <= 100
        && !entry.service_role_key.is_empty()
        && db_ok
        && storage_ok
        && tls_ok
        && schemas_ok;
    ok.then(|| InstanceDef {
        id: entry.id,
        label: entry.label,
        environment: entry.environment,
        secrets: InstanceSecrets {
            db_url: Secret::new(entry.db_url),
            storage_url: Secret::new(entry.storage_url),
            service_role_key: Secret::new(entry.service_role_key),
            app_schemas: entry.app_schemas,
        },
    })
}

/// Unix: the secret file must be a regular file with mode 0600 or 0400 (R2).
fn read_private_file(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0o600 && mode != 0o400 {
            return None;
        }
    }
    std::fs::read_to_string(path).ok()
}

/// The instances file: a non-empty JSON array of entries with unique ids.
fn load_instances(path: &Path) -> Option<Vec<InstanceDef>> {
    let content = read_private_file(path)?;
    let entries: Vec<InstanceEntry> = serde_json::from_str(&content).ok()?;
    if entries.is_empty() || entries.len() > 32 {
        return None;
    }
    let instances: Vec<InstanceDef> = entries
        .into_iter()
        .map(instance_from_entry)
        .collect::<Option<_>>()?;
    let mut seen = std::collections::HashSet::new();
    instances
        .iter()
        .all(|i| seen.insert(i.id.clone()))
        .then_some(instances)
}

impl BackupConfig {
    /// Load from an injected key lookup (no process-env mutation in tests). `bind_host` is
    /// the address the listener binds; it alone decides the transport.
    ///
    /// Reason precedence (F-01): NOT_CONFIGURED, INVALID_CONFIG, then KEY_UNAVAILABLE.
    pub fn load<F>(lookup: F, bind_host: &str) -> BackupConfigState
    where
        F: Fn(&str) -> Option<String>,
    {
        let disabled = |reason| BackupConfigState::Disabled { reason };

        if lookup("BACKUP_ENABLED").as_deref() != Some("true") {
            return disabled(DisabledReason::NotConfigured);
        }
        let transport = if is_loopback_bind(bind_host) {
            Transport::Loopback
        } else {
            Transport::Proxied
        };
        match Self::parse(&lookup, transport) {
            Some(Ok(config)) => BackupConfigState::Enabled(config),
            Some(Err(key_error)) => disabled(DisabledReason::KeyUnavailable(key_error)),
            None => disabled(DisabledReason::InvalidConfig),
        }
    }

    /// Validate every setting of an enabled configuration; `None` means INVALID_CONFIG. The
    /// encryption keys come last, so a key error means that everything else is valid.
    fn parse<F>(lookup: &F, transport: Transport) -> Option<Result<BackupConfig, KeySettingsError>>
    where
        F: Fn(&str) -> Option<String>,
    {
        let b = BackupBounds::default();
        let bounds_ok =
            bound_matches_default(lookup("BACKUP_STAGING_EXPIRY_SECS"), b.staging_expiry_secs)
                && bound_matches_default(lookup("BACKUP_ORPHAN_GRACE_SECS"), b.orphan_grace_secs)
                && bound_matches_default(
                    lookup("BACKUP_SWEEP_INTERVAL_SECS"),
                    b.sweep_interval_secs,
                )
                && bound_matches_default(
                    lookup("BACKUP_CLEANUP_MAX_ATTEMPTS"),
                    b.cleanup_max_attempts,
                )
                && bound_matches_default(
                    lookup("BACKUP_CLEANUP_BACKOFF_SECS"),
                    b.cleanup_backoff_secs,
                )
                && bound_matches_default(
                    lookup("BACKUP_MAX_CONCURRENT_JOBS"),
                    b.max_concurrent_jobs,
                )
                && bound_matches_default(lookup("BACKUP_RETENTION_DAYS"), b.retention_days)
                && lookup("BACKUP_ESCALATION_OWNER")
                    .is_none_or(|owner| owner == b.escalation_owner);
        if !bounds_ok {
            return None;
        }
        // Settable inside a finite range (R2, G4): a per-step budget of 1..60 minutes, an
        // allocation limit up to the DB ceiling, and a total at least as large as one allocation.
        let job_deadline_secs = ranged(
            lookup("BACKUP_JOB_DEADLINE_SECS"),
            b.job_deadline_secs,
            60..=3600,
        )?;
        let alloc_max_bytes = ranged(
            lookup("BACKUP_ALLOC_MAX_BYTES"),
            b.alloc_max_bytes,
            MIB..=ALLOC_CEILING_BYTES,
        )?;
        let total_max_bytes = ranged(
            lookup("BACKUP_TOTAL_MAX_BYTES"),
            b.total_max_bytes,
            alloc_max_bytes..=(1024 * 1024 * MIB),
        )?;
        let bounds = BackupBounds {
            job_deadline_secs,
            alloc_max_bytes,
            total_max_bytes,
            ..b
        };

        let storage_root = PathBuf::from(required_text(lookup("BACKUP_STORAGE_ROOT"))?);
        if validate_storage_root(&storage_root, &[]).is_err() {
            return None;
        }

        let allowed_hosts = parse_allowed_hosts(lookup("BACKUP_ALLOWED_HOSTS"))?;
        if transport == Transport::Proxied && allowed_hosts.is_empty() {
            return None;
        }

        let instances_file =
            lookup("BACKUP_INSTANCES_FILE").unwrap_or_else(|| DEFAULT_INSTANCES_FILE.to_string());
        let instances = load_instances(Path::new(&instances_file))?;
        let allowed_origins = parse_origins(lookup("BACKUP_ALLOWED_ORIGINS"))?;
        let request_timeout_secs = required_positive(lookup("BACKUP_REQUEST_TIMEOUT_SECS"))?;
        let max_header_bytes = required_positive(lookup("BACKUP_MAX_HEADER_BYTES"))?;
        let max_storage_objects =
            ranged(lookup("BACKUP_MAX_STORAGE_OBJECTS"), 10_000, 1..=100_000)?;
        let upload_timeout_secs = ranged(lookup("BACKUP_UPLOAD_TIMEOUT_SECS"), 600, 10..=3600)?;

        Some(
            load_key_ring(lookup, LEGACY_KEY_SETTINGS).map(|encryption_keys| BackupConfig {
                instances,
                encryption_keys,
                storage_root,
                bounds,
                allowed_origins,
                allowed_hosts,
                transport,
                request_timeout_secs,
                max_header_bytes,
                max_storage_objects,
                upload_timeout_secs,
            }),
        )
    }

    /// Thin wrapper over `load` using the process environment (`HOST` is the bind host).
    pub fn from_env() -> BackupConfigState {
        // A present but non-UTF-8 value must fail validation rather than count as absent.
        let lookup =
            |key: &str| std::env::var_os(key).map(|value| value.into_string().unwrap_or_default());
        let host = lookup("HOST").unwrap_or_else(|| "127.0.0.1".to_string());
        Self::load(lookup, &host)
    }
}

/// F-39: true only for an IP literal in 127.0.0.0/8 or ::1.
pub fn is_loopback_bind(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Why a storage root was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageRootError {
    NotAbsolute,
    UnderForbiddenPath,
    ReparsePoint,
    /// Contains `..` or a verbatim/device prefix, so the real location cannot be compared.
    UnresolvedPath,
    /// Exists but is not a directory.
    NotDirectory,
    /// Metadata could not be read (and the error was not "missing").
    Inaccessible,
    /// Unix only: root not mode 0700 (TS-02 definition).
    NotPrivate,
}

fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// Compare path components as the platform file system would (case-insensitive on Windows).
fn is_under(root: &Path, forbidden: &Path) -> bool {
    #[cfg(windows)]
    {
        let fold = |p: &Path| -> Vec<String> {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                .collect()
        };
        fold(root).starts_with(&fold(forbidden))
    }
    #[cfg(not(windows))]
    {
        root.starts_with(forbidden)
    }
}

/// CFG-04 check: absolute, free of `..` and verbatim prefixes, no reparse point or symlink on any
/// existing component, a private directory, and not equal to or beneath any `forbidden` entry.
pub fn validate_storage_root(root: &Path, forbidden: &[PathBuf]) -> Result<(), StorageRootError> {
    use std::path::{Component, Prefix};

    if !root.is_absolute() {
        return Err(StorageRootError::NotAbsolute);
    }
    for component in root.components() {
        match component {
            Component::ParentDir => return Err(StorageRootError::UnresolvedPath),
            Component::Prefix(p)
                if matches!(
                    p.kind(),
                    Prefix::Verbatim(_)
                        | Prefix::VerbatimUNC(..)
                        | Prefix::VerbatimDisk(_)
                        | Prefix::DeviceNS(_)
                ) =>
            {
                return Err(StorageRootError::UnresolvedPath)
            }
            _ => {}
        }
    }
    if forbidden.iter().any(|f| is_under(root, f)) {
        return Err(StorageRootError::UnderForbiddenPath);
    }
    // Every existing ancestor must be link-free; a missing one is the storage layer's to create.
    for path in root.ancestors() {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => {
                if is_reparse_point(&meta) {
                    return Err(StorageRootError::ReparsePoint);
                }
                if path == root {
                    if !meta.is_dir() {
                        return Err(StorageRootError::NotDirectory);
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if meta.permissions().mode() & 0o777 != 0o700 {
                            return Err(StorageRootError::NotPrivate);
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(StorageRootError::Inaccessible),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    type Env = HashMap<String, String>;

    fn test_root() -> String {
        crate::test_temp_dir()
            .join("makara-backup-config-test-root")
            .to_string_lossy()
            .into_owned()
    }

    /// Enabled, otherwise valid configuration with no bound keys set (defaults apply).
    /// `HOST` in the map is the bind host (test convenience; `load` takes it separately).
    fn valid_env() -> Env {
        let dir = crate::test_temp_dir().join(format!("backup-config-{}", uuid::Uuid::new_v4()));
        let mut env = crate::domain::instance::test_env::env(
            &dir,
            Path::new(&test_root()),
            &[("local-1", "local")],
        );
        env.insert(
            "BACKUP_ALLOWED_ORIGINS".to_string(),
            "http://localhost:3000".to_string(),
        );
        env
    }

    fn load(env: &Env) -> BackupConfigState {
        let host = env
            .get("HOST")
            .cloned()
            .unwrap_or_else(|| "127.0.0.1".to_string());
        BackupConfig::load(|k| env.get(k).cloned(), &host)
    }

    fn with(key: &str, value: &str) -> Env {
        let mut env = valid_env();
        env.insert(key.to_string(), value.to_string());
        env
    }

    fn without(key: &str) -> Env {
        let mut env = valid_env();
        env.remove(key);
        env
    }

    fn assert_invalid(env: &Env, what: &str) {
        assert_eq!(
            load(env),
            BackupConfigState::Disabled {
                reason: DisabledReason::InvalidConfig
            },
            "{what}"
        );
    }

    fn assert_enabled(env: &Env, what: &str) -> BackupConfig {
        match load(env) {
            BackupConfigState::Enabled(cfg) => cfg,
            other => panic!("{what}: expected Enabled, got {other:?}"),
        }
    }

    /// TS-01, Q-05, T-13: owner-approved values exactly (CFG-05..CFG-15).
    #[test]
    fn defaults_match_owner_values() {
        let b = BackupBounds::default();
        assert_eq!(b.staging_expiry_secs, 24 * 60 * 60);
        assert_eq!(b.orphan_grace_secs, 60 * 60);
        assert_eq!(b.sweep_interval_secs, 15 * 60);
        assert_eq!(b.cleanup_max_attempts, 3);
        assert_eq!(b.cleanup_backoff_secs, 60);
        assert_eq!(b.job_deadline_secs, 10 * 60);
        assert_eq!(b.max_concurrent_jobs, 1);
        assert_eq!(b.alloc_max_bytes, 256 * 1024 * 1024);
        assert_eq!(b.total_max_bytes, 1024 * 1024 * 1024);
        assert_eq!(b.retention_days, 30);
        assert_eq!(b.escalation_owner, "project_owner");

        // The same values must come out of the environment path when no bound key is set.
        let cfg = assert_enabled(&valid_env(), "defaults via load");
        assert_eq!(cfg.bounds, b);
    }

    fn not_configured() -> BackupConfigState {
        BackupConfigState::Disabled {
            reason: DisabledReason::NotConfigured,
        }
    }

    /// TS-02: enabled flag absent or not exactly `true` gives NOT_CONFIGURED; `true` enables.
    /// Strict matching [D]: `TRUE`, `1`, `yes`, empty and padded values are "not true".
    #[test]
    fn disabled_unless_backup_enabled_is_true() {
        assert_enabled(&valid_env(), "BACKUP_ENABLED=true");
        let mut envs = vec![without("BACKUP_ENABLED")];
        for v in ["false", "TRUE", "True", "1", "yes", "", " true", "true "] {
            envs.push(with("BACKUP_ENABLED", v));
        }
        for env in envs {
            assert_eq!(
                load(&env),
                not_configured(),
                "{:?}",
                env.get("BACKUP_ENABLED")
            );
        }
    }

    /// TS-02, FD F-01 main flow: NOT_CONFIGURED is decided first, before bind and key validation.
    #[test]
    fn not_configured_takes_precedence() {
        // (b) fully empty environment (default deployment): NOT_CONFIGURED, never INVALID_CONFIG.
        assert_eq!(
            BackupConfig::load(|_| None, "127.0.0.1"),
            not_configured(),
            "empty environment"
        );
        // (a) flag absent or false with a non-loopback HOST: F-01 order gives NOT_CONFIGURED.
        let mut absent = without("BACKUP_ENABLED");
        absent.insert("HOST".into(), "0.0.0.0".into());
        assert_eq!(load(&absent), not_configured(), "absent flag + 0.0.0.0");
        let mut falsy = with("BACKUP_ENABLED", "false");
        falsy.insert("HOST".into(), "0.0.0.0".into());
        assert_eq!(load(&falsy), not_configured(), "false flag + 0.0.0.0");
        // Flag false with an invalid bound is still NOT_CONFIGURED.
        let mut bad = with("BACKUP_ENABLED", "false");
        bad.insert("BACKUP_JOB_DEADLINE_SECS".into(), "59".into());
        assert_eq!(load(&bad), not_configured(), "flag false + invalid bound");
    }

    /// R1: a non-loopback bind no longer disables backup; it selects the proxied transport,
    /// which needs a non-empty `BACKUP_ALLOWED_HOSTS` (else INVALID_CONFIG).
    #[test]
    fn proxied_bind_requires_an_allowed_hosts_list() {
        let mut env = valid_env();
        env.insert("HOST".into(), "0.0.0.0".into());
        assert_invalid(&env, "0.0.0.0 without BACKUP_ALLOWED_HOSTS");
        env.insert("BACKUP_ALLOWED_HOSTS".into(), "cms-api.example".into());
        let cfg = assert_enabled(&env, "0.0.0.0 with allowed hosts");
        assert_eq!(cfg.transport(), Transport::Proxied);
        assert_eq!(cfg.allowed_hosts(), ["cms-api.example".to_string()]);
        for bad in [
            "*",
            "http://cms-api.example",
            "cms-api.example/x",
            "a b",
            ",",
            "-a.example",
        ] {
            env.insert("BACKUP_ALLOWED_HOSTS".into(), bad.into());
            assert_invalid(&env, bad);
        }
        env.insert("BACKUP_ALLOWED_HOSTS".into(), "".into());
        assert_invalid(&env, "empty allowed hosts");
    }

    /// TS-02: the closed set includes null; Enabled projects to None, each Disabled to its string.
    #[test]
    fn disabled_reason_projection_covers_null() {
        assert_eq!(load(&valid_env()).disabled_reason(), None);
        assert_eq!(
            load(&without("BACKUP_ENABLED")).disabled_reason(),
            Some("NOT_CONFIGURED")
        );
        assert_eq!(
            load(&with("HOST", "0.0.0.0")).disabled_reason(),
            Some("INVALID_CONFIG")
        );
        assert_eq!(
            load(&without("BACKUP_STORAGE_ROOT")).disabled_reason(),
            Some("INVALID_CONFIG")
        );
        // HOST present but empty is a non-loopback value (F-39), not the 127.0.0.1 default.
        assert_eq!(
            load(&with("HOST", "")).disabled_reason(),
            Some("INVALID_CONFIG")
        );
    }

    /// TS-02 / FD F-01 / IFC 8: invalid config never panics and never becomes an Err; it is
    /// always `Disabled`. Table-driven over every bad value. The gateway-still-starts and
    /// 503 BACKUP_DISABLED part (validate_config returns Ok) is deferred to WU-08/WU-10.
    #[test]
    fn invalid_config_always_yields_disabled_state() {
        let mut bad_envs: Vec<(String, Env)> = vec![];
        for (key, _, below, above) in BOUND_CASES {
            if RANGED_KEYS.contains(&key) {
                continue; // covered by `ranged_bounds_accept_only_their_range`
            }
            for v in [
                below.to_string(),
                above.to_string(),
                "abc".into(),
                "".into(),
                "0".into(),
            ] {
                bad_envs.push((format!("{key}={v:?}"), with(key, &v)));
            }
        }
        for key in [
            "BACKUP_STORAGE_ROOT",
            "BACKUP_INSTANCES_FILE",
            "CMS_ENCRYPTION_KEY_FILE",
            "BACKUP_ALLOWED_ORIGINS",
            "BACKUP_REQUEST_TIMEOUT_SECS",
            "BACKUP_MAX_HEADER_BYTES",
        ] {
            bad_envs.push((format!("{key} absent"), without(key)));
            bad_envs.push((format!("{key} empty"), with(key, "")));
        }
        for (what, env) in bad_envs {
            let state = std::panic::catch_unwind(|| load(&env))
                .unwrap_or_else(|_| panic!("{what}: load must not panic"));
            assert!(
                matches!(state, BackupConfigState::Disabled { .. }),
                "{what}: expected Disabled, got {state:?}"
            );
        }
    }

    /// R1 wiring: HOST defaults to loopback; any other bind is the proxied transport, which
    /// stays enabled once BACKUP_ALLOWED_HOSTS is set.
    #[test]
    fn host_default_is_loopback_and_other_binds_are_proxied() {
        let cfg = assert_enabled(&without("HOST"), "HOST absent defaults to loopback");
        assert_eq!(cfg.transport(), Transport::Loopback);
        assert_eq!(
            assert_enabled(&with("HOST", "127.0.0.1"), "HOST 127.0.0.1").transport(),
            Transport::Loopback
        );
        for host in ["0.0.0.0", "::", "localhost", "192.168.1.10"] {
            let mut env = with("HOST", host);
            env.insert("BACKUP_ALLOWED_HOSTS".into(), "cms-api.example:8989".into());
            assert_eq!(
                assert_enabled(&env, host).transport(),
                Transport::Proxied,
                "HOST={host}"
            );
        }
    }

    /// TS-02: closed disabled_reason set spelling.
    #[test]
    fn disabled_reason_closed_set_spelling() {
        assert_eq!(DisabledReason::NotConfigured.as_str(), "NOT_CONFIGURED");
        assert_eq!(DisabledReason::InvalidConfig.as_str(), "INVALID_CONFIG");
        let key_error = KeySettingsError {
            setting: "CMS_ENCRYPTION_KEY_FILE",
            code: "INVALID_KEY",
        };
        assert_eq!(
            DisabledReason::KeyUnavailable(key_error).as_str(),
            "KEY_UNAVAILABLE"
        );
    }

    /// TS-02: CFG-02..CFG-04 required when enabled; storage root must be absolute.
    #[test]
    fn enabled_without_storage_root_refuses() {
        assert_invalid(&without("BACKUP_STORAGE_ROOT"), "CFG-04 missing");
        assert_invalid(&with("BACKUP_STORAGE_ROOT", ""), "CFG-04 empty");
        assert_invalid(
            &with("BACKUP_STORAGE_ROOT", "relative/dir"),
            "CFG-04 relative",
        );
        let cfg = assert_enabled(&valid_env(), "valid baseline");
        assert_eq!(cfg.storage_root, PathBuf::from(test_root()));
        assert_eq!(cfg.instances().len(), 1);
        assert_eq!(cfg.instances()[0].id, "local-1");
        assert_eq!(cfg.instances()[0].label, "Instance local-1");
    }

    /// Scratch directory removed on drop (also on panic). Links are removed before the tree
    /// so cleanup never follows them.
    struct Scratch {
        dir: PathBuf,
        links: Vec<PathBuf>,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = crate::test_temp_dir()
                .join(format!("makara-backup-wu01-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir, links: vec![] }
        }

        fn link(&mut self, name: &str, target: &Path) -> PathBuf {
            let link = self.dir.join(name);
            make_dir_link(&link, target);
            self.links.push(link.clone());
            link
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            for l in &self.links {
                let _ = std::fs::remove_dir(l);
                #[cfg(unix)]
                let _ = std::fs::remove_file(l);
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[cfg(unix)]
    fn set_mode(p: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Create a directory link (symlink on Unix, junction on Windows) at `link` to `target`.
    fn make_dir_link(link: &Path, target: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            let out = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(out.status.success(), "mklink /J failed");
        }
    }

    /// TS-02 definition, T-14: forbidden set is an explicit input.
    /// T-14 is only partially evidenced on Windows: no owner-only ACL check, so only the
    /// absolute / reparse-point / forbidden-set rules apply there.
    #[test]
    fn storage_root_rejects_forbidden_and_relative_paths() {
        let mut sc = Scratch::new("root");
        let t = sc.dir.clone();
        let repo = t.join("repo");
        let data = repo.join("data");
        let public_x = repo.join("apps").join("web").join("public").join("x");
        let private_root = t.join("private").join("root");
        let allowed_target = t.join("private").join("target");
        for d in [&data, &public_x, &private_root, &allowed_target] {
            std::fs::create_dir_all(d).unwrap();
        }
        #[cfg(unix)]
        {
            set_mode(&private_root, 0o700);
            set_mode(&allowed_target, 0o700);
        }
        let link_forbidden = sc.link("link-to-repo", &repo);
        let link_allowed = sc.link("link-to-allowed", &allowed_target);
        let forbidden = vec![repo.clone()];

        let results = (
            validate_storage_root(&repo, &forbidden),
            validate_storage_root(&data, &forbidden),
            validate_storage_root(&public_x, &forbidden),
            validate_storage_root(Path::new("relative/dir"), &forbidden),
            validate_storage_root(&link_forbidden, &forbidden),
            validate_storage_root(&private_root, &forbidden),
            validate_storage_root(&link_allowed, &forbidden),
        );

        assert_eq!(
            results.0,
            Err(StorageRootError::UnderForbiddenPath),
            "equal to forbidden"
        );
        assert_eq!(
            results.1,
            Err(StorageRootError::UnderForbiddenPath),
            "beneath forbidden"
        );
        assert_eq!(
            results.2,
            Err(StorageRootError::UnderForbiddenPath),
            "web/public child"
        );
        assert_eq!(results.3, Err(StorageRootError::NotAbsolute), "relative");
        assert!(
            matches!(
                results.4,
                Err(StorageRootError::ReparsePoint) | Err(StorageRootError::UnderForbiddenPath)
            ),
            "link to forbidden dir must be rejected as reparse point or forbidden, got {:?}",
            results.4
        );
        assert_eq!(results.5, Ok(()), "private root accepted");
        assert_eq!(
            results.6,
            Err(StorageRootError::ReparsePoint),
            "link/junction to an allowed directory is still a reparse point"
        );
    }

    /// TS-02 definition, Unix only: "private" means the root is mode 0700.
    #[cfg(unix)]
    #[test]
    fn storage_root_must_be_private_on_unix() {
        let sc = Scratch::new("mode");
        let root = sc.dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        set_mode(&root, 0o755);
        assert_eq!(
            validate_storage_root(&root, &[]),
            Err(StorageRootError::NotPrivate)
        );
        set_mode(&root, 0o700);
        assert_eq!(validate_storage_root(&root, &[]), Ok(()));
    }

    /// (key, default, below, above) for CFG-05..CFG-14.
    const BOUND_CASES: [(&str, u64, u64, u64); 10] = [
        ("BACKUP_STAGING_EXPIRY_SECS", 86_400, 86_399, 86_401),
        ("BACKUP_ORPHAN_GRACE_SECS", 3_600, 3_599, 3_601),
        ("BACKUP_SWEEP_INTERVAL_SECS", 900, 899, 901),
        ("BACKUP_CLEANUP_MAX_ATTEMPTS", 3, 2, 4),
        ("BACKUP_CLEANUP_BACKOFF_SECS", 60, 59, 61),
        ("BACKUP_JOB_DEADLINE_SECS", 600, 599, 601),
        ("BACKUP_MAX_CONCURRENT_JOBS", 1, 0, 2),
        (
            "BACKUP_ALLOC_MAX_BYTES",
            268_435_456,
            268_435_455,
            268_435_457,
        ),
        (
            "BACKUP_TOTAL_MAX_BYTES",
            1_073_741_824,
            1_073_741_823,
            1_073_741_825,
        ),
        ("BACKUP_RETENTION_DAYS", 30, 29, 31),
    ];

    /// Keys settable inside a finite range (R2, G4) instead of only their default.
    const RANGED_KEYS: [&str; 3] = [
        "BACKUP_JOB_DEADLINE_SECS",
        "BACKUP_ALLOC_MAX_BYTES",
        "BACKUP_TOTAL_MAX_BYTES",
    ];

    #[test]
    fn ranged_bounds_accept_only_their_range() {
        const MIB: u64 = 1024 * 1024;
        let ok = |pairs: &[(&str, u64)]| {
            let mut env = valid_env();
            for (k, v) in pairs {
                env.insert((*k).into(), v.to_string());
            }
            env
        };
        let cfg = assert_enabled(&ok(&[("BACKUP_JOB_DEADLINE_SECS", 60)]), "min deadline");
        assert_eq!(cfg.bounds().job_deadline_secs(), 60);
        assert_enabled(&ok(&[("BACKUP_JOB_DEADLINE_SECS", 3600)]), "max deadline");
        assert_invalid(&ok(&[("BACKUP_JOB_DEADLINE_SECS", 59)]), "deadline below");
        assert_invalid(&ok(&[("BACKUP_JOB_DEADLINE_SECS", 3601)]), "deadline above");
        let cfg = assert_enabled(&ok(&[("BACKUP_ALLOC_MAX_BYTES", MIB)]), "min alloc");
        assert_eq!(cfg.bounds().alloc_max_bytes(), MIB);
        assert_enabled(
            &ok(&[("BACKUP_ALLOC_MAX_BYTES", 256 * MIB)]),
            "ceiling alloc",
        );
        assert_invalid(&ok(&[("BACKUP_ALLOC_MAX_BYTES", MIB - 1)]), "alloc below");
        assert_invalid(
            &ok(&[("BACKUP_ALLOC_MAX_BYTES", 256 * MIB + 1)]),
            "alloc above DB ceiling",
        );
        // The total must be at least one allocation.
        assert_enabled(
            &ok(&[
                ("BACKUP_ALLOC_MAX_BYTES", 64 * MIB),
                ("BACKUP_TOTAL_MAX_BYTES", 64 * MIB),
            ]),
            "total == alloc",
        );
        assert_invalid(
            &ok(&[
                ("BACKUP_ALLOC_MAX_BYTES", 64 * MIB),
                ("BACKUP_TOTAL_MAX_BYTES", 64 * MIB - 1),
            ]),
            "total < alloc",
        );
        assert_enabled(
            &ok(&[("BACKUP_TOTAL_MAX_BYTES", 10 * 1024 * MIB)]),
            "large total",
        );
        assert_invalid(
            &ok(&[("BACKUP_TOTAL_MAX_BYTES", 2 * 1024 * 1024 * MIB)]),
            "absurd total",
        );
    }

    /// New limits: finite ranges with defaults (R2).
    #[test]
    fn storage_object_and_upload_limits_have_finite_ranges() {
        let cfg = assert_enabled(&valid_env(), "defaults");
        assert_eq!(cfg.max_storage_objects(), 10_000);
        assert_eq!(cfg.upload_timeout_secs(), 600);
        for (key, bad) in [
            ("BACKUP_MAX_STORAGE_OBJECTS", "0"),
            ("BACKUP_MAX_STORAGE_OBJECTS", "100001"),
            ("BACKUP_UPLOAD_TIMEOUT_SECS", "9"),
            ("BACKUP_UPLOAD_TIMEOUT_SECS", "3601"),
        ] {
            assert_invalid(&with(key, bad), &format!("{key}={bad}"));
        }
    }

    fn assert_key_unavailable(env: &Env, setting: &'static str, code: &'static str) {
        assert_eq!(
            load(env),
            BackupConfigState::Disabled {
                reason: DisabledReason::KeyUnavailable(KeySettingsError { setting, code })
            }
        );
    }

    /// Writes a file with this mode beside the test configuration and returns its path.
    #[cfg(unix)]
    fn key_file(env: &Env, name: &str, content: &str, mode: u32) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = Path::new(&env["CMS_ENCRYPTION_KEY_FILE"]).with_file_name(name);
        std::fs::write(&path, content).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path.to_string_lossy().into_owned()
    }

    const OLD_KEY_B64: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=";

    #[test]
    fn one_key_setting_enables_backup() {
        let cfg = assert_enabled(&valid_env(), "only CMS_ENCRYPTION_KEY_FILE");
        assert_eq!(
            cfg.encryption_keys().active_key_id(),
            "cms-5403074f696d681c"
        );
    }

    #[test]
    fn key_unavailable_only_when_other_settings_are_valid() {
        let mut env = with("CMS_ENCRYPTION_KEY_FILE", "/no/such/file");
        assert_key_unavailable(&env, "CMS_ENCRYPTION_KEY_FILE", "KEY_FILE_UNREADABLE");
        env.insert("BACKUP_MAX_HEADER_BYTES".into(), "0".into());
        assert_invalid(&env, "another setting is wrong too");
        env.insert("BACKUP_ENABLED".into(), "false".into());
        assert_eq!(load(&env), not_configured());
    }

    /// AC3: missing, empty, not base64, 31 bytes, symlink, mode 0644.
    #[cfg(unix)]
    #[test]
    fn each_bad_key_file_disables_backup() {
        let env = valid_env();
        let link = key_file(&env, "target", OLD_KEY_B64, 0o600) + "-link";
        std::os::unix::fs::symlink(link.trim_end_matches("-link"), &link).unwrap();
        let thirty_one = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHg==";
        for (file, code) in [
            ("/no/such/file".to_owned(), "KEY_FILE_UNREADABLE"),
            (key_file(&env, "empty", "", 0o600), "INVALID_KEY"),
            (key_file(&env, "text", "not base64!!", 0o600), "INVALID_KEY"),
            (key_file(&env, "short", thirty_one, 0o600), "INVALID_KEY"),
            (link, "KEY_FILE_NOT_REGULAR"),
            (
                key_file(&env, "loose", OLD_KEY_B64, 0o644),
                "KEY_FILE_INSECURE_MODE",
            ),
        ] {
            let mut env = env.clone();
            env.insert("CMS_ENCRYPTION_KEY_FILE".into(), file);
            assert_key_unavailable(&env, "CMS_ENCRYPTION_KEY_FILE", code);
        }
    }

    #[cfg(unix)]
    #[test]
    fn old_backup_key_is_loaded_read_only() {
        let mut env = valid_env();
        let old = key_file(&env, "old", OLD_KEY_B64, 0o600);
        env.insert("BACKUP_ENCRYPTION_KEY_ID".into(), "old-backup-key".into());
        env.insert("BACKUP_ENCRYPTION_KEY_FILE".into(), old);
        let cfg = assert_enabled(&env, "old and new key");
        assert!(cfg.encryption_keys().contains_key_id("old-backup-key"));
        assert_eq!(
            cfg.encryption_keys().active_key_id(),
            "cms-5403074f696d681c"
        );

        env.insert("CMS_ENCRYPTION_KEY_FILE".into(), "/no/such/file".into());
        assert_key_unavailable(&env, "CMS_ENCRYPTION_KEY_FILE", "KEY_FILE_UNREADABLE");
    }

    #[cfg(unix)]
    #[test]
    fn broken_old_backup_key_disables_backup() {
        let mut env = valid_env();
        let loose = key_file(&env, "old", OLD_KEY_B64, 0o644);
        env.insert("BACKUP_ENCRYPTION_KEY_ID".into(), "old-backup-key".into());
        env.insert("BACKUP_ENCRYPTION_KEY_FILE".into(), loose);
        assert_key_unavailable(&env, "BACKUP_ENCRYPTION_KEY_FILE", "KEY_FILE_INSECURE_MODE");
        env.insert("BACKUP_ENCRYPTION_KEY_ID".into(), " padded ".into());
        assert_key_unavailable(&env, "BACKUP_ENCRYPTION_KEY_ID", "KEY_ID_INVALID");
    }

    /// The AI transition settings do not concern backup.
    #[test]
    fn broken_old_ai_key_does_not_affect_backup() {
        let mut env = valid_env();
        env.insert("AI_ENCRYPTION_KEY_ID".into(), "ai-key-1".into());
        env.insert("AI_ENCRYPTION_KEY_FILE".into(), "/no/such/file".into());
        assert_enabled(&env, "broken AI key");
    }

    /// R2: the instances file fails closed.
    #[test]
    fn instances_file_fails_closed() {
        let dir =
            crate::test_temp_dir().join(format!("backup-config-files-{}", uuid::Uuid::new_v4()));
        let base = crate::domain::instance::test_env::env(
            &dir,
            Path::new(&test_root()),
            &[("local-1", "local"), ("stg-1", "staging")],
        );
        let cfg = assert_enabled(&base, "two instances");
        assert_eq!(cfg.instances().len(), 2);
        assert_eq!(cfg.instances()[1].environment, Environment::Staging);
        let file = base["BACKUP_INSTANCES_FILE"].clone();
        let write = |content: &str, mode: u32| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            std::fs::write(&file, content).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            }
            let _ = mode;
        };
        let entry = |extra: &str| {
            format!(
                r#"[{{"id":"a","label":"A","environment":"local","db_url":"postgres://u:p@h/db","storage_url":"http://h:5000","service_role_key":"k","app_schemas":["public"]{extra}}}]"#
            )
        };
        write(&entry(""), 0o600);
        assert_enabled(&base, "single entry");
        write(&entry(""), 0o400);
        assert_enabled(&base, "mode 0400");
        #[cfg(unix)]
        {
            write(&entry(""), 0o644);
            assert_invalid(&base, "group/world readable instances file");
            write(&entry(""), 0o666);
            assert_invalid(&base, "world writable instances file");
        }
        write("[]", 0o600);
        assert_invalid(&base, "empty array");
        write("not json", 0o600);
        assert_invalid(&base, "not json");
        write(&entry(r#","endpoint":"http://x""#), 0o600);
        assert_invalid(&base, "unknown field");
        let dup = format!("[{0},{0}]", &entry("")[1..entry("").len() - 1]);
        write(&dup, 0o600);
        assert_invalid(&base, "duplicate ids");
        // Non-local needs TLS everywhere.
        let staging = |db: &str, st: &str| {
            format!(
                r#"[{{"id":"s","label":"S","environment":"staging","db_url":"{db}","storage_url":"{st}","service_role_key":"k","app_schemas":["public"]}}]"#
            )
        };
        write(&staging("postgres://u:p@h/db", "https://h"), 0o600);
        assert_invalid(&base, "staging without sslmode");
        write(
            &staging("postgres://u:p@h/db?sslmode=require", "http://h"),
            0o600,
        );
        assert_invalid(&base, "staging with http storage");
        write(
            &staging("postgres://u:p@h/db?sslmode=verify-full", "https://h"),
            0o600,
        );
        assert_enabled(&base, "staging with TLS");
        // Schema names are identifiers; auth and storage are never app schemas.
        for bad in ["Public", "a b", "auth", "storage", ""] {
            write(
                &entry("").replace(r#"["public"]"#, &format!(r#"["{bad}"]"#)),
                0o600,
            );
            assert_invalid(&base, bad);
        }
    }

    /// R2: secrets never show in `Debug` of the config.
    #[test]
    fn config_debug_is_redacted() {
        let cfg = assert_enabled(&valid_env(), "baseline");
        let debug = format!("{cfg:?}");
        for secret in [
            "db-canary-password",
            "service-canary-key",
            crate::domain::instance::test_env::KEY_B64,
        ] {
            assert!(!debug.contains(secret), "{secret} leaked in {debug}");
        }
    }

    /// TS-02: non-numeric, empty, negative, fractional or zero bound values refuse the capability.
    #[test]
    fn invalid_numeric_env_refuses_capability() {
        for (key, _, _, _) in BOUND_CASES {
            for bad in ["abc", "", "-1", "1.5", "0"] {
                assert_invalid(&with(key, bad), &format!("{key}={bad:?}"));
            }
        }
    }

    /// TS-02 [D]: only canonical decimal digits are accepted (no sign, no leading zero, no
    /// padding), and overflow is invalid. Spelling variants of the default are NOT the default.
    #[test]
    fn non_canonical_and_overflowing_numbers_are_invalid() {
        for (key, default, _, _) in BOUND_CASES {
            for bad in [
                format!("+{default}"),
                format!("0{default}"),
                format!(" {default}"),
                format!("{default} "),
                "18446744073709551616".to_string(),
                "4294967296".to_string(),
            ] {
                // 4 GiB is a valid total byte limit now that it is range-settable.
                if key == "BACKUP_TOTAL_MAX_BYTES" && bad == "4294967296" {
                    continue;
                }
                assert_invalid(&with(key, &bad), &format!("{key}={bad:?}"));
            }
        }
        for key in ["BACKUP_REQUEST_TIMEOUT_SECS", "BACKUP_MAX_HEADER_BYTES"] {
            for bad in ["+30", "030", " 30", "30 ", "18446744073709551616"] {
                assert_invalid(&with(key, bad), &format!("{key}={bad:?}"));
            }
        }
    }

    /// TS-02 / Q-05 [Q]: CFG-15 is the owner decision `project_owner`; the environment must
    /// not override it. Either the key is ignored (owner stays project_owner) or the config is
    /// INVALID_CONFIG; any other outcome fails.
    #[test]
    fn escalation_owner_cannot_be_overridden() {
        match load(&with("BACKUP_ESCALATION_OWNER", "someone_else")) {
            BackupConfigState::Enabled(cfg) => {
                assert_eq!(cfg.bounds.escalation_owner, "project_owner")
            }
            BackupConfigState::Disabled { reason } => {
                assert_eq!(reason, DisabledReason::InvalidConfig)
            }
        }
    }

    /// TS-02, FD F-01 bounds rule: only the owner-approved default is valid, per key.
    #[test]
    fn bounds_other_than_default_disable_with_invalid_config() {
        for (key, default, below, above) in BOUND_CASES {
            let cfg = assert_enabled(&with(key, &default.to_string()), &format!("{key} default"));
            assert_eq!(
                cfg.bounds,
                BackupBounds::default(),
                "{key} default keeps owner bounds"
            );
            if RANGED_KEYS.contains(&key) {
                continue; // settable inside a range, see `ranged_bounds_accept_only_their_range`
            }
            assert_invalid(
                &with(key, &below.to_string()),
                &format!("{key} below default"),
            );
            assert_invalid(
                &with(key, &above.to_string()),
                &format!("{key} above default"),
            );
        }
        // CFG-15 is fixed to project_owner.
        assert_eq!(
            assert_enabled(&valid_env(), "baseline")
                .bounds
                .escalation_owner,
            "project_owner"
        );
    }

    /// TS-02: CFG-17 and CFG-18 have no approved default; absent or malformed is INVALID_CONFIG.
    #[test]
    fn ingress_limits_required() {
        for key in ["BACKUP_REQUEST_TIMEOUT_SECS", "BACKUP_MAX_HEADER_BYTES"] {
            assert_invalid(&without(key), &format!("{key} absent"));
            for bad in ["", "0", "abc", "-1", "1.5"] {
                assert_invalid(&with(key, bad), &format!("{key}={bad:?}"));
            }
        }
        let cfg = assert_enabled(&valid_env(), "valid ingress limits");
        assert_eq!(cfg.request_timeout_secs, 30);
        assert_eq!(cfg.max_header_bytes, 16_384);
    }

    /// TS-02, T-04: CFG-16 required, exact origins, no wildcard.
    #[test]
    fn allowed_origins_required_and_well_formed() {
        assert_invalid(&without("BACKUP_ALLOWED_ORIGINS"), "missing");
        for bad in [
            "",
            "*",
            "http://*.example.com",
            "localhost:3000",
            "not an origin",
            "http://localhost:3000/some/path",
            "http://localhost:3000,*",
            "http://localhost:3000/",
        ] {
            assert_invalid(
                &with("BACKUP_ALLOWED_ORIGINS", bad),
                &format!("origins={bad:?}"),
            );
        }
        let one = assert_enabled(&valid_env(), "single origin");
        assert_eq!(
            one.allowed_origins,
            vec!["http://localhost:3000".to_string()]
        );
        let two = assert_enabled(
            &with(
                "BACKUP_ALLOWED_ORIGINS",
                "http://localhost:3000,http://127.0.0.1:3000",
            ),
            "two origins",
        );
        assert_eq!(
            two.allowed_origins,
            vec![
                "http://localhost:3000".to_string(),
                "http://127.0.0.1:3000".to_string()
            ]
        );
    }

    /// TS-08a, AC-005 S1, T-04, F-39: loopback IP literals pass; everything else fails.
    /// One test holds both halves so it is red against any permissive or restrictive stub.
    /// Pinned [D]: `[::1]` (bracketed) and `::ffff:127.0.0.1` (IPv4-mapped) are not bare
    /// 127.0.0.0/8 or ::1 literals, so they are non-loopback.
    #[test]
    fn is_loopback_bind_accepts_only_loopback_ip_literals() {
        for host in [
            "127.0.0.1",
            "127.0.0.2",
            "127.255.255.255",
            "::1",
            "0:0:0:0:0:0:0:1",
        ] {
            assert!(is_loopback_bind(host), "{host} must be loopback");
        }
        for host in [
            "0.0.0.0",
            "::",
            "localhost",
            "example.com",
            "192.168.1.10",
            "10.0.0.1",
            "8.8.8.8",
            "2001:db8::1",
            "",
            "not-an-ip",
            "127.0.0.1:8080",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(!is_loopback_bind(host), "{host:?} must not be loopback");
        }
    }

    /// Unix needs the root private for validation to get past the mode check.
    fn make_private_dir(p: &Path) {
        std::fs::create_dir_all(p).unwrap();
        #[cfg(unix)]
        set_mode(p, 0o700);
    }

    /// CFG-04, T-14 (behaviour 1): a link on an ANCESTOR of the root is refused, not only on the leaf.
    #[test]
    fn storage_root_rejects_link_on_ancestor() {
        let mut sc = Scratch::new("ancestor");
        let real = sc.dir.join("real");
        make_private_dir(&real.join("sub"));
        let link = sc.link("lnk", &real);
        let existing_child = link.join("sub");
        let missing_child = link.join("missing").join("deeper");
        assert_eq!(
            validate_storage_root(&existing_child, &[]),
            Err(StorageRootError::ReparsePoint),
            "existing root under a linked ancestor"
        );
        assert_eq!(
            validate_storage_root(&missing_child, &[]),
            Err(StorageRootError::ReparsePoint),
            "missing root under a linked ancestor"
        );
        assert_eq!(validate_storage_root(&real.join("sub"), &[]), Ok(()));
    }

    /// CFG-04, T-14 (behaviour 2): `..` makes the real location unknowable.
    #[test]
    fn storage_root_rejects_parent_dir_component() {
        let sc = Scratch::new("parentdir");
        let root = sc.dir.join("a").join("..").join("b");
        assert_eq!(
            validate_storage_root(&root, &[]),
            Err(StorageRootError::UnresolvedPath)
        );
    }

    /// CFG-04, T-14 (behaviour 2, Windows): verbatim prefixes are not comparable.
    #[cfg(windows)]
    #[test]
    fn storage_root_rejects_verbatim_prefix_on_windows() {
        let sc = Scratch::new("verbatim");
        let root = PathBuf::from(format!(r"\\?\{}", sc.dir.join("root").display()));
        assert!(root.is_absolute());
        assert_eq!(
            validate_storage_root(&root, &[]),
            Err(StorageRootError::UnresolvedPath)
        );
    }

    /// CFG-04, T-14 (behaviour 3, Windows): forbidden comparison ignores case.
    #[cfg(windows)]
    #[test]
    fn forbidden_comparison_is_case_insensitive_on_windows() {
        let forbidden = vec![PathBuf::from(r"C:\Repo")];
        assert_eq!(
            validate_storage_root(Path::new(r"c:\repo\data"), &forbidden),
            Err(StorageRootError::UnderForbiddenPath)
        );
        assert_eq!(
            validate_storage_root(Path::new(r"C:\REPO"), &forbidden),
            Err(StorageRootError::UnderForbiddenPath)
        );
        assert_eq!(
            validate_storage_root(Path::new(r"c:\repository\data"), &forbidden),
            Ok(()),
            "a sibling sharing a prefix is not under the forbidden path"
        );
    }

    /// CFG-04, T-14 (behaviour 4): an existing regular file cannot be a root.
    #[test]
    fn storage_root_rejects_existing_file() {
        let sc = Scratch::new("file");
        let file = sc.dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            validate_storage_root(&file, &[]),
            Err(StorageRootError::NotDirectory)
        );
    }

    /// CFG-04, T-14 (behaviour 5): a metadata error other than NotFound is Inaccessible.
    /// An interior NUL byte makes the metadata call fail with InvalidInput on every platform.
    #[test]
    fn storage_root_metadata_error_is_inaccessible() {
        let sc = Scratch::new("nul");
        let root = sc.dir.join("bad\0name");
        assert!(root.is_absolute());
        assert_eq!(
            validate_storage_root(&root, &[]),
            Err(StorageRootError::Inaccessible)
        );
    }

    /// AC-003 S3, T-11 (behaviour 6): padded required text is INVALID_CONFIG, via injected lookup.
    #[test]
    fn padded_required_text_is_invalid_config() {
        for (pre, post) in [(" ", ""), ("", " "), (" ", " "), ("\t", "\n")] {
            let value = format!("{pre}{}{post}", test_root());
            assert_invalid(&with("BACKUP_STORAGE_ROOT", &value), &format!("{value:?}"));
        }
        assert_enabled(
            &with("BACKUP_STORAGE_ROOT", &test_root()),
            "unpadded control",
        );
    }

    /// Probe run in a child process by `from_env_non_utf8_value_fails_validation` (inert alone).
    #[test]
    fn from_env_child_probe() {
        let Ok(mode) = std::env::var("MAKARA_CFG_CHILD") else {
            return;
        };
        let state = BackupConfig::from_env();
        match mode.as_str() {
            "invalid" => assert_eq!(
                state,
                BackupConfigState::Disabled {
                    reason: DisabledReason::InvalidConfig
                }
            ),
            "valid" => assert!(matches!(state, BackupConfigState::Enabled(_)), "{state:?}"),
            other => panic!("unknown mode {other}"),
        }
        println!("CHILD_PROBE_RAN {mode}");
    }

    /// AC-003 S3, T-11 (behaviour 6): a present but non-UTF-8 value is invalid, not absent.
    /// Runs `from_env` in a child process so this process's environment is never mutated.
    #[test]
    fn from_env_non_utf8_value_fails_validation() {
        use std::ffi::OsString;
        #[cfg(windows)]
        let bad: OsString = {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[0x61, 0xD800, 0x62])
        };
        #[cfg(unix)]
        let bad: OsString = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![0x61, 0xFF, 0x62])
        };
        let run = |mode: &str, retention_days: &OsString| {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.arg("--exact")
                .arg(format!(
                    "{}::from_env_child_probe",
                    module_path!().split_once("::").unwrap().1
                ))
                .arg("--nocapture")
                .arg("--test-threads=1")
                .env_remove("HOST")
                .env("MAKARA_CFG_CHILD", mode);
            for (k, v) in valid_env() {
                cmd.env(k, v);
            }
            cmd.env("BACKUP_RETENTION_DAYS", retention_days);
            let out = cmd.output().unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(
                out.status.success() && stdout.contains(&format!("CHILD_PROBE_RAN {mode}")),
                "child {mode} failed: {stdout}{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run("valid", &OsString::from("30"));
        run("invalid", &bad);
    }

    /// AC-003 S3, T-11, T-14 (behaviour 7): `load` refuses a link or file as storage root.
    #[test]
    fn load_refuses_link_or_file_storage_root() {
        let mut sc = Scratch::new("loadroot");
        let real = sc.dir.join("real");
        make_private_dir(&real);
        let link = sc.link("lnk", &real);
        let under_link = link.join("sub");
        let file = sc.dir.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        let root = |p: &Path| p.to_string_lossy().into_owned();
        assert_enabled(
            &with("BACKUP_STORAGE_ROOT", &root(&real)),
            "real dir control",
        );
        assert_invalid(&with("BACKUP_STORAGE_ROOT", &root(&link)), "link root");
        assert_invalid(
            &with("BACKUP_STORAGE_ROOT", &root(&under_link)),
            "root beneath a link",
        );
        assert_invalid(&with("BACKUP_STORAGE_ROOT", &root(&file)), "file root");
    }

    /// AC-003 S3, T-11 (behaviour 8): origin port must be canonical and within 1..=65535.
    #[test]
    fn origin_port_bounds_are_enforced() {
        for bad in [
            "http://localhost:0",
            "http://localhost:65536",
            "http://localhost:99999",
            "http://localhost:",
            "http://localhost:00080",
            "http://localhost:-1",
        ] {
            assert_invalid(&with("BACKUP_ALLOWED_ORIGINS", bad), bad);
        }
        for good in ["http://localhost:1", "https://localhost:65535"] {
            assert_enabled(&with("BACKUP_ALLOWED_ORIGINS", good), good);
        }
    }

    /// AC-003 S3, T-11 (behaviour 8): host labels may not start or end with '-'.
    #[test]
    fn origin_host_label_hyphen_edges_refused() {
        for bad in [
            "http://-a.example",
            "http://a-.example",
            "http://a.-b.example",
            "http://a.b-.example",
        ] {
            assert_invalid(&with("BACKUP_ALLOWED_ORIGINS", bad), bad);
        }
        assert_enabled(
            &with("BACKUP_ALLOWED_ORIGINS", "http://a-b.ex-ample:8080"),
            "inner hyphen control",
        );
    }
}

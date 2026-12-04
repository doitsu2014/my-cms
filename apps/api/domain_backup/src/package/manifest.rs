//! Plaintext `manifest.json` schema (format version 1). Maps are `BTreeMap` so the
//! serialization is deterministic. The manifest never holds any key except the wrapped one.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const FORMAT_VERSION: u32 = 1;
pub const ALG: &str = "AES-256-GCM";

/// Allowed `ComponentEntry::name` values.
pub const COMPONENT_NAMES: [&str; 5] = [
    "database",
    "auth",
    "storage_buckets",
    "storage_objects",
    "storage_blob",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u32,
    pub package_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub source: SourceInfo,
    pub versions: Versions,
    pub consistency: String,
    pub encryption: Encryption,
    pub components: Vec<ComponentEntry>,
    pub counts: Counts,
    pub flagged_objects: Vec<FlaggedObject>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub instance_id: String,
    pub label: String,
    pub environment: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    pub pg_major: u32,
    pub pg_server_version: String,
    pub app_migrations: BTreeMap<String, String>,
    pub auth_schema_version: String,
    pub storage_migration: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encryption {
    pub alg: String,
    pub key_id: String,
    pub wrapped_key: String,
}

/// `bytes` is the plaintext size; the ZIP entry is `bytes + 28` long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentEntry {
    pub name: String,
    pub entry: String,
    pub bytes: u64,
    pub plain_sha256: String,
    pub cipher_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub tables: BTreeMap<String, u64>,
    pub auth_users: u64,
    pub storage_buckets: u64,
    pub storage_objects: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlaggedObject {
    pub bucket: String,
    pub name: String,
    pub reason: String,
}

/// Everything the caller supplies at `finish`; the rest of the manifest is derived.
#[derive(Debug, Clone)]
pub struct ManifestMeta {
    pub created_at: DateTime<Utc>,
    pub source: SourceInfo,
    pub versions: Versions,
    pub consistency: String,
    pub counts: Counts,
    pub flagged_objects: Vec<FlaggedObject>,
}

//! `PackageStore` port: the `backup_packages` index of created, uploaded and recovery-point
//! packages (R5, R7, R8). A package row points at the allocation that owns its file; the file
//! itself is always read through `FixtureStorage`.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::job_store::StoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Created,
    Uploaded,
    RecoveryPoint,
}

impl PackageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PackageKind::Created => "created",
            PackageKind::Uploaded => "uploaded",
            PackageKind::RecoveryPoint => "recovery_point",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "created" => Some(PackageKind::Created),
            "uploaded" => Some(PackageKind::Uploaded),
            "recovery_point" => Some(PackageKind::RecoveryPoint),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreflightStatus {
    Pending,
    Passed,
    Rejected,
}

impl PreflightStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PreflightStatus::Pending => "pending",
            PreflightStatus::Passed => "passed",
            PreflightStatus::Rejected => "rejected",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(PreflightStatus::Pending),
            "passed" => Some(PreflightStatus::Passed),
            "rejected" => Some(PreflightStatus::Rejected),
            _ => None,
        }
    }
}

/// The latest preflight verdict of a package. A verdict is only valid for `target`.
#[derive(Debug, Clone, PartialEq)]
pub struct PreflightVerdict {
    pub status: PreflightStatus,
    pub target: String,
    pub reason_code: Option<String>,
    pub report: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewPackage {
    pub id: Uuid,
    pub kind: PackageKind,
    pub instance_id: String,
    pub actor_sub: String,
    pub job_id: Option<Uuid>,
    pub allocation_id: Uuid,
    pub sha256: String,
    pub bytes: i64,
    pub manifest: Value,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackageRow {
    pub id: Uuid,
    pub kind: PackageKind,
    pub instance_id: String,
    pub actor_sub: String,
    pub job_id: Option<Uuid>,
    pub allocation_id: Uuid,
    pub sha256: String,
    pub bytes: i64,
    pub manifest: Value,
    pub preflight: Option<PreflightVerdict>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl PackageRow {
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        self.expires_at <= now
    }
}

#[async_trait]
pub trait PackageStore: Send + Sync {
    async fn insert(&self, package: NewPackage) -> Result<(), StoreError>;
    async fn get(&self, id: Uuid) -> Result<Option<PackageRow>, StoreError>;
    /// Replaces the stored verdict. `NotFound` when the package does not exist.
    async fn set_preflight(&self, id: Uuid, verdict: PreflightVerdict) -> Result<(), StoreError>;
}

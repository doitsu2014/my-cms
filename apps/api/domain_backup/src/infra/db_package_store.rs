//! PostgreSQL adapter for `PackageStore` (R5, R7, R8). Plain parameterised SQL.

use async_trait::async_trait;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, DbErr, QueryResult, Statement, Value,
};
use uuid::Uuid;

use super::db_job_store::map_db;
use crate::ports::job_store::StoreError;
use crate::ports::package_store::{
    NewPackage, PackageKind, PackageRow, PackageStore, PreflightStatus, PreflightVerdict,
};

const COLUMNS: &str = "id, kind, instance_id, actor_sub, job_id, allocation_id, sha256, bytes, \
     manifest, preflight_status, preflight_target, preflight_reason, preflight_report, \
     created_at, expires_at";

#[derive(Debug, Clone)]
pub struct DbPackageStore {
    conn: DatabaseConnection,
}

impl DbPackageStore {
    pub fn new(conn: DatabaseConnection) -> Self {
        Self { conn }
    }
}

fn pg(sql: &str, values: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, sql, values)
}

fn row(r: &QueryResult) -> Result<PackageRow, StoreError> {
    let get = |_| StoreError::Persistence;
    let kind: String = r.try_get("", "kind").map_err(get)?;
    let status: Option<String> = r.try_get("", "preflight_status").map_err(get)?;
    let target: Option<String> = r.try_get("", "preflight_target").map_err(get)?;
    let preflight = match (status, target) {
        (Some(status), Some(target)) => Some(PreflightVerdict {
            status: PreflightStatus::parse(&status).ok_or(StoreError::Persistence)?,
            target,
            reason_code: r.try_get("", "preflight_reason").map_err(get)?,
            report: r.try_get("", "preflight_report").map_err(get)?,
        }),
        _ => None,
    };
    Ok(PackageRow {
        id: r.try_get("", "id").map_err(get)?,
        kind: PackageKind::parse(&kind).ok_or(StoreError::Persistence)?,
        instance_id: r.try_get("", "instance_id").map_err(get)?,
        actor_sub: r.try_get("", "actor_sub").map_err(get)?,
        job_id: r.try_get("", "job_id").map_err(get)?,
        allocation_id: r.try_get("", "allocation_id").map_err(get)?,
        sha256: r
            .try_get::<String>("", "sha256")
            .map_err(get)?
            .trim()
            .to_owned(),
        bytes: r.try_get("", "bytes").map_err(get)?,
        manifest: r.try_get("", "manifest").map_err(get)?,
        preflight,
        created_at: r.try_get("", "created_at").map_err(get)?,
        expires_at: r.try_get("", "expires_at").map_err(get)?,
    })
}

/// One package row, on a connection or inside the caller's transaction.
pub(super) async fn insert_package(
    conn: &impl ConnectionTrait,
    p: NewPackage,
) -> Result<(), DbErr> {
    conn.execute(pg(
        "INSERT INTO backup_packages (id, kind, instance_id, actor_sub, job_id, \
         allocation_id, sha256, bytes, manifest, created_at, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        vec![
            p.id.into(),
            p.kind.as_str().into(),
            p.instance_id.into(),
            p.actor_sub.into(),
            p.job_id.into(),
            p.allocation_id.into(),
            p.sha256.into(),
            p.bytes.into(),
            p.manifest.into(),
            p.created_at.into(),
            p.expires_at.into(),
        ],
    ))
    .await
    .map(|_| ())
}

#[async_trait]
impl PackageStore for DbPackageStore {
    async fn insert(&self, package: NewPackage) -> Result<(), StoreError> {
        insert_package(&self.conn, package)
            .await
            .map_err(|e| map_db(&e))
    }

    async fn get(&self, id: Uuid) -> Result<Option<PackageRow>, StoreError> {
        let found = self
            .conn
            .query_one(pg(
                &format!("SELECT {COLUMNS} FROM backup_packages WHERE id = $1"),
                vec![id.into()],
            ))
            .await
            .map_err(|e| map_db(&e))?;
        found.as_ref().map(row).transpose()
    }

    async fn set_preflight(&self, id: Uuid, v: PreflightVerdict) -> Result<(), StoreError> {
        let updated = self
            .conn
            .execute(pg(
                "UPDATE backup_packages SET preflight_status = $1, preflight_target = $2, \
                 preflight_reason = $3, preflight_report = $4 WHERE id = $5",
                vec![
                    v.status.as_str().into(),
                    v.target.into(),
                    v.reason_code.into(),
                    v.report.into(),
                    id.into(),
                ],
            ))
            .await
            .map_err(|e| map_db(&e))?;
        if updated.rows_affected() == 1 {
            Ok(())
        } else {
            Err(StoreError::NotFound)
        }
    }
}

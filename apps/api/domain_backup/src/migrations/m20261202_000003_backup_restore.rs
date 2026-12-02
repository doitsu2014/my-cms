//! Real backup and restore schema (R5, R7, R13): new operations and terminal states,
//! `backup_jobs.step` and `package_id`, the `backup_packages` table and two audit columns.
//!
//! - Legacy `backup_db_slice` rows keep their U1 guard (`backup_jobs_u1_status_guard` is
//!   untouched) and their trigger edges.
//! - `backup_jobs.package_id` is a plain column with no foreign key (G2): the retention purge
//!   deletes packages and allocations before jobs, and a `SET NULL` action would hit the
//!   terminal-immutable trigger.
//! - `backup_audit` is append-only (UPDATE, DELETE and TRUNCATE are blocked) but `ALTER TABLE
//!   ADD COLUMN` is not, so the new columns are added in place.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName, Debug)]
pub struct Migration;

const UP_STATEMENTS: &[&str] = &[
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_operation_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_operation_check CHECK (operation IN ('backup_db_slice', 'backup', 'restore'))",
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_synthetic_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_synthetic_check CHECK (synthetic = (operation = 'backup_db_slice'))",
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_terminal_finished_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_terminal_finished_check CHECK ((status IN ('incomplete', 'failed', 'succeeded', 'recovery-required')) = (finished_at IS NOT NULL))",
    "ALTER TABLE backup_jobs ADD COLUMN package_id uuid NULL",
    "ALTER TABLE backup_jobs ADD COLUMN step text NULL",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_step_check CHECK (step IS NULL OR step IN ('capture', 'package', 'recovery_point', 'db_apply', 'storage_apply', 'verify', 'rollback'))",
    "CREATE TABLE backup_packages (
        id uuid PRIMARY KEY,
        kind text NOT NULL,
        instance_id text NOT NULL,
        actor_sub text NOT NULL,
        job_id uuid NULL REFERENCES backup_jobs (id),
        allocation_id uuid NOT NULL REFERENCES backup_allocations (id),
        sha256 char(64) NOT NULL,
        bytes bigint NOT NULL,
        manifest jsonb NOT NULL,
        preflight_status text NULL,
        preflight_target text NULL,
        preflight_reason text NULL,
        preflight_report jsonb NULL,
        created_at timestamptz NOT NULL,
        expires_at timestamptz NOT NULL,
        CONSTRAINT backup_packages_kind_check CHECK (kind IN ('created', 'uploaded', 'recovery_point')),
        CONSTRAINT backup_packages_bytes_check CHECK (bytes > 0 AND bytes <= 268435456),
        CONSTRAINT backup_packages_preflight_check CHECK (preflight_status IS NULL OR preflight_status IN ('pending', 'passed', 'rejected'))
    )",
    "CREATE INDEX backup_packages_instance_created_idx ON backup_packages (instance_id, created_at DESC)",
    "CREATE INDEX backup_packages_expires_at_idx ON backup_packages (expires_at)",
    "CREATE INDEX backup_packages_job_id_idx ON backup_packages (job_id)",
    "CREATE UNIQUE INDEX backup_packages_allocation_id_idx ON backup_packages (allocation_id)",
    "ALTER TABLE backup_audit ADD COLUMN IF NOT EXISTS source_instance_id text NULL",
    "ALTER TABLE backup_audit ADD COLUMN IF NOT EXISTS package_id uuid NULL",
    "CREATE OR REPLACE FUNCTION backup_jobs_terminal_immutable_fn() RETURNS trigger
     LANGUAGE plpgsql
     SET search_path = pg_catalog, public
     AS $$
     BEGIN
         IF OLD.status IN ('failed', 'incomplete', 'succeeded', 'recovery-required') THEN
             RAISE EXCEPTION 'backup_jobs_terminal_immutable: terminal job % cannot be updated', OLD.id;
         END IF;
         IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
             (OLD.status = 'queued' AND NEW.status IN ('running', 'failed'))
             OR (OLD.status = 'running' AND NEW.status = 'failed')
             OR (OLD.status = 'running' AND NEW.status = 'incomplete' AND OLD.operation = 'backup_db_slice')
             OR (OLD.status = 'running' AND NEW.status = 'succeeded' AND OLD.operation IN ('backup', 'restore'))
             OR (OLD.status = 'running' AND NEW.status = 'recovery-required' AND OLD.operation = 'restore')
         ) THEN
             RAISE EXCEPTION 'backup_jobs_terminal_immutable: status transition % -> % is not allowed', OLD.status, NEW.status;
         END IF;
         RETURN NEW;
     END
     $$",
];

/// Restores the U1 shape. Only reachable when `refuse_unsafe_down` finds no audit rows and no
/// live allocation, so there is nothing real to lose; a row that violates an old check still
/// stops the revert.
const DOWN_STATEMENTS: &[&str] = &[
    "DROP TABLE IF EXISTS backup_packages",
    "ALTER TABLE backup_jobs DROP CONSTRAINT IF EXISTS backup_jobs_step_check",
    "ALTER TABLE backup_jobs DROP COLUMN IF EXISTS step",
    "ALTER TABLE backup_jobs DROP COLUMN IF EXISTS package_id",
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_terminal_finished_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_terminal_finished_check CHECK ((status IN ('incomplete', 'failed')) = (finished_at IS NOT NULL))",
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_synthetic_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_synthetic_check CHECK (synthetic = true)",
    "ALTER TABLE backup_jobs DROP CONSTRAINT backup_jobs_operation_check",
    "ALTER TABLE backup_jobs ADD CONSTRAINT backup_jobs_operation_check CHECK (operation = 'backup_db_slice')",
    "CREATE OR REPLACE FUNCTION backup_jobs_terminal_immutable_fn() RETURNS trigger
     LANGUAGE plpgsql
     SET search_path = pg_catalog, public
     AS $$
     BEGIN
         IF OLD.status IN ('failed', 'incomplete') THEN
             RAISE EXCEPTION 'backup_jobs_terminal_immutable: terminal job % cannot be updated', OLD.id;
         END IF;
         IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
             (OLD.status = 'queued' AND NEW.status IN ('running', 'failed'))
             OR (OLD.status = 'running' AND NEW.status IN ('incomplete', 'failed'))
         ) THEN
             RAISE EXCEPTION 'backup_jobs_terminal_immutable: status transition % -> % is not allowed', OLD.status, NEW.status;
         END IF;
         RETURN NEW;
     END
     $$",
    // The audit columns stay: backup_audit is append-only and its rows are retained.
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in UP_STATEMENTS {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        super::refuse_unsafe_down(manager).await?;
        let conn = manager.get_connection();
        for sql in DOWN_STATEMENTS {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }
}

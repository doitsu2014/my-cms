use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use sea_orm_migration::prelude::*;

#[derive(Debug, DeriveMigrationName)]
pub struct OauthTablesMigration;

#[async_trait::async_trait]
impl MigrationTrait for OauthTablesMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            r#"CREATE TABLE IF NOT EXISTS oauth_clients (
                    client_id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    redirect_uris TEXT NOT NULL,
                    token_endpoint_auth_method TEXT NOT NULL DEFAULT 'none',
                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                )"#,
            r#"CREATE TABLE IF NOT EXISTS oauth_authorization_codes (
                    code_hash BYTEA PRIMARY KEY,
                    client_id TEXT NOT NULL,
                    redirect_uri TEXT NOT NULL,
                    resource TEXT NOT NULL,
                    scope TEXT NOT NULL,
                    sub TEXT NOT NULL,
                    code_challenge TEXT NOT NULL,
                    expires_at TIMESTAMPTZ NOT NULL,
                    used_at TIMESTAMPTZ
                )"#,
            r#"CREATE TABLE IF NOT EXISTS oauth_access_tokens (
                    token_hash BYTEA PRIMARY KEY,
                    sub TEXT NOT NULL,
                    resource TEXT NOT NULL,
                    scope TEXT NOT NULL,
                    expires_at TIMESTAMPTZ NOT NULL,
                    revoked_at TIMESTAMPTZ
                )"#,
            r#"CREATE TABLE IF NOT EXISTS oauth_refresh_tokens (
                    token_hash BYTEA PRIMARY KEY,
                    access_hash BYTEA NOT NULL,
                    sub TEXT NOT NULL,
                    resource TEXT NOT NULL,
                    scope TEXT NOT NULL,
                    expires_at TIMESTAMPTZ NOT NULL,
                    revoked_at TIMESTAMPTZ
                )"#,
        ] {
            conn.execute(Statement::from_string(DatabaseBackend::Postgres, sql.to_string()))
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "DROP TABLE IF EXISTS oauth_refresh_tokens",
            "DROP TABLE IF EXISTS oauth_access_tokens",
            "DROP TABLE IF EXISTS oauth_authorization_codes",
            "DROP TABLE IF EXISTS oauth_clients",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }
}

/// Client binding for tokens (R10c) and `expires_at` indexes for the purge (R10a).
/// Additive and idempotent; rows written before it have no `client_id` and cannot be
/// refreshed.
#[derive(Debug, DeriveMigrationName)]
pub struct OauthTokenBindingMigration;

#[async_trait::async_trait]
impl MigrationTrait for OauthTokenBindingMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "ALTER TABLE oauth_access_tokens ADD COLUMN IF NOT EXISTS client_id TEXT",
            "ALTER TABLE oauth_refresh_tokens ADD COLUMN IF NOT EXISTS client_id TEXT",
            "CREATE INDEX IF NOT EXISTS oauth_authorization_codes_expires_at_idx ON oauth_authorization_codes (expires_at)",
            "CREATE INDEX IF NOT EXISTS oauth_access_tokens_expires_at_idx ON oauth_access_tokens (expires_at)",
            "CREATE INDEX IF NOT EXISTS oauth_refresh_tokens_expires_at_idx ON oauth_refresh_tokens (expires_at)",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "DROP INDEX IF EXISTS oauth_refresh_tokens_expires_at_idx",
            "DROP INDEX IF EXISTS oauth_access_tokens_expires_at_idx",
            "DROP INDEX IF EXISTS oauth_authorization_codes_expires_at_idx",
            "ALTER TABLE oauth_refresh_tokens DROP COLUMN IF EXISTS client_id",
            "ALTER TABLE oauth_access_tokens DROP COLUMN IF EXISTS client_id",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }
}

/// Connected-apps columns (M1): last use of an access token, grant time carried across
/// refresh rotation, and the first-party flag. Additive and idempotent.
#[derive(Debug, DeriveMigrationName)]
pub struct OauthGrantsMigration;

#[async_trait::async_trait]
impl MigrationTrait for OauthGrantsMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "ALTER TABLE oauth_access_tokens ADD COLUMN IF NOT EXISTS last_used_at TIMESTAMPTZ",
            "ALTER TABLE oauth_refresh_tokens ADD COLUMN IF NOT EXISTS granted_at TIMESTAMPTZ",
            "ALTER TABLE oauth_clients ADD COLUMN IF NOT EXISTS first_party BOOLEAN NOT NULL DEFAULT FALSE",
            "CREATE INDEX IF NOT EXISTS oauth_refresh_tokens_sub_client_idx ON oauth_refresh_tokens (sub, client_id)",
            "CREATE INDEX IF NOT EXISTS oauth_access_tokens_sub_client_idx ON oauth_access_tokens (sub, client_id)",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "DROP INDEX IF EXISTS oauth_access_tokens_sub_client_idx",
            "DROP INDEX IF EXISTS oauth_refresh_tokens_sub_client_idx",
            "ALTER TABLE oauth_clients DROP COLUMN IF EXISTS first_party",
            "ALTER TABLE oauth_refresh_tokens DROP COLUMN IF EXISTS granted_at",
            "ALTER TABLE oauth_access_tokens DROP COLUMN IF EXISTS last_used_at",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }
}

/// Admin approval of a registered client (shown as "verified by your admin" instead of
/// "not verified"). Set only through the administrator API, never by registration.
#[derive(Debug, DeriveMigrationName)]
pub struct OauthClientVerifyMigration;

#[async_trait::async_trait]
impl MigrationTrait for OauthClientVerifyMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "ALTER TABLE oauth_clients ADD COLUMN IF NOT EXISTS verified_at TIMESTAMPTZ",
            "ALTER TABLE oauth_clients ADD COLUMN IF NOT EXISTS verified_by TEXT",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        for sql in [
            "ALTER TABLE oauth_clients DROP COLUMN IF EXISTS verified_by",
            "ALTER TABLE oauth_clients DROP COLUMN IF EXISTS verified_at",
        ] {
            conn.execute_unprepared(sql).await?;
        }
        Ok(())
    }
}

/// Descriptor for the OAuth schema. `run` applies every OAuth migration in order, each
/// idempotent, so the schema stays one descriptor.
pub const OAUTH_MIGRATION_ID: &str = "m20261214_000001_oauth_tables";

pub fn migration_descriptors() -> Vec<domain_interface::MigrationDescriptor> {
    vec![domain_interface::MigrationDescriptor {
        id: OAUTH_MIGRATION_ID,
        depends_on: &[],
    }]
}

pub async fn run(conn: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    let manager = SchemaManager::new(conn);
    OauthTablesMigration.up(&manager).await?;
    OauthTokenBindingMigration.up(&manager).await?;
    OauthGrantsMigration.up(&manager).await?;
    OauthClientVerifyMigration.up(&manager).await
}

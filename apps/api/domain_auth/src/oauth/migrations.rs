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

pub const OAUTH_MIGRATION_ID: &str = "m20261214_000001_oauth_tables";

pub fn migration_descriptors() -> Vec<domain_interface::MigrationDescriptor> {
    vec![domain_interface::MigrationDescriptor {
        id: OAUTH_MIGRATION_ID,
        depends_on: &[],
    }]
}

pub async fn run(conn: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    let manager = SchemaManager::new(conn);
    OauthTablesMigration.up(&manager).await
}

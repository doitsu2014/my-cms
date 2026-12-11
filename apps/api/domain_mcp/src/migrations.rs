use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use sea_orm_migration::prelude::*;

#[derive(Debug, DeriveMigrationName)]
pub struct McpCredentialsMigration;

#[async_trait::async_trait]
impl MigrationTrait for McpCredentialsMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute(Statement::from_string(
                DatabaseBackend::Postgres,
                r#"
                CREATE TABLE IF NOT EXISTS mcp_credentials (
                    id UUID PRIMARY KEY,
                    user_id TEXT NOT NULL,
                    secret_hash TEXT NOT NULL,
                    audience TEXT NOT NULL,
                    expires_at TIMESTAMPTZ NOT NULL,
                    revoked_at TIMESTAMPTZ,
                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                )
                "#
                .to_string(),
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS mcp_credentials")
            .await?;
        Ok(())
    }
}

pub const MCP_MIGRATION_ID: &str = "m20261210_000001_mcp_credentials";

pub fn migration_descriptors() -> Vec<domain_interface::MigrationDescriptor> {
    vec![domain_interface::MigrationDescriptor {
        id: MCP_MIGRATION_ID,
        depends_on: &[],
    }]
}

pub async fn run(conn: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    let manager = SchemaManager::new(conn);
    McpCredentialsMigration.up(&manager).await
}

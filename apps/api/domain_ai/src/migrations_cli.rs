//! Runs only this domain's pending migrations in its own `seaql_migrations_ai` table.

use std::collections::HashSet;

use sea_orm::{ConnectionTrait, DatabaseBackend, Statement, TransactionTrait};
use sea_orm_migration::{MigrationTrait, MigratorTrait, SchemaManager};

use crate::migrations::{Migrator, AI_MIGRATION_IDS};

pub async fn run(conn: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    // The `seaql_migrations` table is shared by posts; `Migrator::up` validation would fail
    // on other domains' applied rows, so apply only this domain's own pending migrations.
    Migrator::install(conn).await?;

    let applied: HashSet<String> = Migrator::get_migration_models(conn)
        .await?
        .into_iter()
        .map(|model| model.version)
        .collect();

    let pending: Vec<Box<dyn MigrationTrait>> = Migrator::migrations()
        .into_iter()
        .filter(|migration| !applied.contains(migration.name()))
        .collect();

    if pending.is_empty() {
        return Ok(());
    }

    let tx = conn.begin().await?;
    for migration in pending {
        let name = migration.name().to_owned();
        migration.up(&SchemaManager::new(&tx)).await?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| sea_orm::DbErr::Custom("system clock before UNIX epoch".into()))?
            .as_secs() as i64;
        tx.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO seaql_migrations_ai (version, applied_at) VALUES ($1, $2)",
            [name.into(), now.into()],
        ))
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn revert(conn: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    Migrator::down(conn, None).await
}

pub fn list_identities() -> Vec<&'static str> {
    AI_MIGRATION_IDS.to_vec()
}

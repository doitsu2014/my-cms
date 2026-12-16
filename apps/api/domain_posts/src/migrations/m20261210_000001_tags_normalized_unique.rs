use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        let collision = conn
            .query_one(Statement::from_string(
                DatabaseBackend::Postgres,
                r#"
                SELECT 1 AS hit
                FROM tags
                GROUP BY lower(btrim(name))
                HAVING COUNT(*) > 1
                LIMIT 1
                "#
                .to_string(),
            ))
            .await?;
        if collision.is_some() {
            return Err(DbErr::Custom(
                "tags have pre-existing normalized name collisions; refuse silent merge"
                    .to_string(),
            ));
        }
        conn.execute_unprepared(
            "CREATE UNIQUE INDEX IF NOT EXISTS tags_name_normalized_uidx ON tags (lower(btrim(name)))",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP INDEX IF EXISTS tags_name_normalized_uidx")
            .await?;
        Ok(())
    }
}

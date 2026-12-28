use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName, Debug)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        conn.execute_unprepared(
            r#"CREATE TABLE IF NOT EXISTS ai_rate_limit_events (
                id BIGSERIAL PRIMARY KEY,
                user_id TEXT NOT NULL,
                requested_at TIMESTAMPTZ NOT NULL
            )"#,
        )
        .await?;
        conn.execute_unprepared(
            "CREATE INDEX IF NOT EXISTS idx_ai_rate_limit_events_user_requested_at ON ai_rate_limit_events (user_id, requested_at)",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        conn.execute_unprepared("DROP INDEX IF EXISTS idx_ai_rate_limit_events_user_requested_at")
            .await?;
        conn.execute_unprepared("DROP TABLE IF EXISTS ai_rate_limit_events")
            .await?;
        Ok(())
    }
}

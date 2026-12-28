use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName, Debug)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let conn = manager.get_connection();
        conn.execute_unprepared(
            r#"CREATE TABLE IF NOT EXISTS ai_provider_settings (
                id SMALLINT PRIMARY KEY CHECK (id = 1),
                provider TEXT NOT NULL CHECK (provider IN ('openai', 'anthropic')),
                endpoint_url TEXT NOT NULL,
                model TEXT NOT NULL DEFAULT '',
                api_key_ciphertext TEXT,
                api_key_key_id TEXT,
                api_key_alg_version SMALLINT,
                api_key_updated_at TIMESTAMPTZ,
                updated_at TIMESTAMPTZ NOT NULL,
                updated_by TEXT NOT NULL
            )"#,
        )
        .await?;
        conn.execute_unprepared(
            r#"INSERT INTO ai_provider_settings
                (id, provider, endpoint_url, model, updated_at, updated_by)
            VALUES (1, 'openai', 'https://api.openai.com/v1', '', now(), 'system')
            ON CONFLICT (id) DO NOTHING"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS ai_provider_settings")
            .await?;
        Ok(())
    }
}

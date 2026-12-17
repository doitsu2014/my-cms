//! Drops the tables of the removed server-side AI translation: `embeddings`
//! (pgvector similarity reuse) and `translation_jobs` (background jobs).
//! `post_translations` and the `vector` extension (a shared Supabase object)
//! are left untouched. `down` recreates both tables empty, not their data.

use sea_orm::ConnectionTrait;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // IF EXISTS: m20260531_000001_pgvector skips `embeddings` without pgvector.
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE IF EXISTS embeddings; DROP TABLE IF EXISTS translation_jobs;",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        super::m20260126_040610_release_300::Migration
            .up(manager)
            .await?;
        super::m20260531_000001_pgvector::Migration
            .up(manager)
            .await
    }
}

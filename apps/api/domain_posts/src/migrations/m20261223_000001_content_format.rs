//! Records the format of every article body and keeps the HTML an article had
//! before its first Markdown save.
//!
//! `content_format` defaults to `html`: existing rows need no rewrite, and an
//! older API image can still insert rows. `original_html` is written by
//! `handlers::post::original_html` and read only by the operator, through SQL.

use sea_orm::ConnectionTrait;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const TABLES: [&str; 2] = ["posts", "post_translations"];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in TABLES {
            manager
                .get_connection()
                .execute_unprepared(&format!(
                    "ALTER TABLE {table} \
                     ADD COLUMN content_format varchar(16) NOT NULL DEFAULT 'html' \
                     CONSTRAINT {table}_content_format_check \
                     CHECK (content_format IN ('html', 'markdown')), \
                     ADD COLUMN original_html text NULL"
                ))
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in TABLES {
            manager
                .get_connection()
                .execute_unprepared(&format!(
                    "ALTER TABLE {table} DROP COLUMN original_html, DROP COLUMN content_format"
                ))
                .await?;
        }
        Ok(())
    }
}

//! The backup of an article's HTML, taken on its first Markdown save.

use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, Statement};
use uuid::Uuid;

use crate::domain::error::AppError;

/// The two tables that hold article bodies.
#[derive(Debug, Clone, Copy)]
pub(crate) enum BodyTable {
    Posts,
    PostTranslations,
}

/// Copies the stored HTML of one row to `original_html`. Run it before the content
/// update, in the same transaction. The database copies the bytes itself, and a
/// backup that already exists is never overwritten.
pub(crate) async fn back_up_original_html(
    tx: &DatabaseTransaction,
    table: BodyTable,
    id: Uuid,
) -> Result<(), AppError> {
    let table = match table {
        BodyTable::Posts => "posts",
        BodyTable::PostTranslations => "post_translations",
    };
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            "UPDATE {table} SET original_html = content \
             WHERE id = $1 AND content_format = 'html' AND original_html IS NULL"
        ),
        [id.into()],
    ))
    .await?;
    Ok(())
}

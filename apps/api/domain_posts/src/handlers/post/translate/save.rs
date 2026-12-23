//! Save a translation produced by an MCP client (`save_post_translation`).
//!
//! Validates the translation against its source post, then creates the
//! language or replaces the existing one (language matched case-insensitively;
//! with several matches the lowest `id` is updated). The server calls no AI.

use sea_orm::{
    sea_query::{Expr, Func},
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use uuid::Uuid;

use super::translation_validator::validate_translation;
use crate::domain::{content_format::ContentFormat, error::AppError, extensions::StringExtension};
use crate::entities::{post_translations, posts};

#[derive(Debug)]
pub struct SavePostTranslationRequest {
    pub post_id: Uuid,
    /// Already shape-checked by the caller.
    pub language_code: String,
    pub title: String,
    pub preview_content: Option<String>,
    pub content: String,
}

#[derive(Debug)]
pub struct SavedPostTranslation {
    pub translation_id: Uuid,
    /// The stored code (the existing row's code when replaced).
    pub language_code: String,
    pub replaced: bool,
}

/// `actor_email` comes from the authenticated caller and is used only for the log line.
pub async fn save_post_translation(
    db: &DatabaseConnection,
    req: SavePostTranslationRequest,
    actor_email: String,
) -> Result<SavedPostTranslation, AppError> {
    let post = posts::Entity::find_by_id(req.post_id)
        .one(db)
        .await?
        .ok_or(AppError::NotFound)?;
    require_text("title", &req.title)?;
    require_text("content", &req.content)?;
    let source_format = ContentFormat::from_stored(&post.content_format);
    validate_translation(&post.content, source_format, &req.content)?;

    let post_id = req.post_id;
    let saved = db
        .transaction::<_, SavedPostTranslation, AppError>(|tx| {
            Box::pin(async move {
                let existing = post_translations::Entity::find()
                    .filter(post_translations::Column::PostId.eq(req.post_id))
                    .filter(
                        Expr::expr(Func::lower(Expr::col(
                            post_translations::Column::LanguageCode,
                        )))
                        .eq(req.language_code.to_lowercase()),
                    )
                    .order_by_asc(post_translations::Column::Id)
                    .one(tx)
                    .await?;
                let replaced = existing.is_some();
                let (id, language_code) = match existing {
                    Some(row) => (row.id, row.language_code),
                    None => (Uuid::new_v4(), req.language_code),
                };
                let model = post_translations::ActiveModel {
                    id: Set(id),
                    post_id: Set(req.post_id),
                    language_code: Set(language_code.clone()),
                    slug: Set(req.title.to_slug()),
                    title: Set(req.title),
                    preview_content: Set(req.preview_content.unwrap_or_default()),
                    content: Set(req.content),
                    ..Default::default()
                };
                if replaced {
                    model.update(tx).await?;
                } else {
                    model.insert(tx).await?;
                }
                Ok(SavedPostTranslation {
                    translation_id: id,
                    language_code,
                    replaced,
                })
            })
        })
        .await?;

    tracing::info!(post_id = %post_id, language = %saved.language_code, replaced = saved.replaced, actor_email = %actor_email, "post translation saved");
    Ok(saved)
}

fn require_text(field: &str, value: &str) -> Result<(), AppError> {
    if value.trim().is_empty() {
        return Err(AppError::Validation(
            field.to_string(),
            "must not be empty".to_string(),
        ));
    }
    Ok(())
}

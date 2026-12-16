//! Plain functions over the translate handler, so other domains (MCP) and the
//! REST routes build the same handler.

use std::sync::Arc;

use chrono::{Duration, Utc};
use sea_orm::sea_query::{Expr, Func};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use uuid::Uuid;

use crate::domain::error::AppError;
use crate::entities::{posts, translation_jobs};
use crate::handlers::post::translate::{
    PostTranslateHandler, PostTranslateHandlerTrait, TranslatePostRequest,
};

/// Build a pgvector-backed `VectorStore` if `OPENAI_API_KEY` is configured.
pub(crate) async fn initialize_vector_store(
    db: Arc<DatabaseConnection>,
    openai_api_key: &str,
) -> Option<Arc<crate::handlers::vector_store::VectorStore>> {
    match crate::handlers::vector_store::VectorStore::new(db, openai_api_key.to_string()).await {
        Ok(vs) => {
            if let Err(e) = vs.initialize_collection().await {
                tracing::error!("Failed to initialize pgvector embeddings table: {}", e);
                None
            } else {
                tracing::info!("pgvector embeddings store ready for use");
                Some(Arc::new(vs))
            }
        }
        Err(e) => {
            tracing::error!("Failed to create pgvector VectorStore: {}", e);
            None
        }
    }
}

/// Start a background translation with the server defaults and return its job id.
/// Refuses (writing nothing) without `OPENAI_API_KEY`, for an unknown post, or
/// while a fresh `pending`/`processing` job exists for the same post and language.
pub async fn start_translation_job(
    db: Arc<DatabaseConnection>,
    post_id: Uuid,
    language: String,
) -> Result<Uuid, AppError> {
    let key = std::env::var("OPENAI_API_KEY")
        .map_err(|_| AppError::OpenAIError("OPENAI_API_KEY environment variable not set".into()))?;

    posts::Entity::find_by_id(post_id)
        .one(db.as_ref())
        .await
        .map_err(AppError::Db)?
        .ok_or(AppError::NotFound)?;

    // ponytail: check-then-insert is not atomic; two simultaneous starts can both
    // pass. The unique index on post_translations then fails the second save, so
    // that job ends `failed` and no data is lost. Add a partial unique index if
    // that ever matters.
    let stale_before: chrono::DateTime<chrono::FixedOffset> =
        (Utc::now() - Duration::minutes(15)).into();
    if let Some(job) = translation_jobs::Entity::find()
        .filter(translation_jobs::Column::PostId.eq(post_id))
        .filter(
            Expr::expr(Func::lower(Expr::col(
                translation_jobs::Column::TargetLanguage,
            )))
            .eq(language.to_lowercase()),
        )
        .filter(translation_jobs::Column::Status.is_in(["pending", "processing"]))
        .filter(translation_jobs::Column::UpdatedAt.gt(stale_before))
        .one(db.as_ref())
        .await
        .map_err(AppError::Db)?
    {
        return Err(AppError::Conflict(format!(
            "translation job {} is already {} for {}",
            job.id, job.status, language
        )));
    }

    PostTranslateHandler {
        db: db.clone(),
        vector_store: initialize_vector_store(db, &key).await,
    }
    .handle_translate_post_background(TranslatePostRequest::new(post_id, language), key)
    .await
}

/// Read one translation job.
pub async fn get_translation_job(
    db: &DatabaseConnection,
    job_id: Uuid,
) -> Result<translation_jobs::Model, AppError> {
    translation_jobs::Entity::find_by_id(job_id)
        .one(db)
        .await
        .map_err(AppError::Db)?
        .ok_or(AppError::NotFound)
}

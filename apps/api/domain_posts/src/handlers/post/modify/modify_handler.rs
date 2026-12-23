use sea_orm::{
    sea_query::Expr, ColumnTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use seaography::itertools::Itertools;
use std::sync::Arc;
use tracing::instrument;
use uuid::Uuid;

use crate::domain::{
    content_format::{decide_body_write, BodyWrite, StoredBody},
    datetime_generator::generate_vietnam_now,
    error::AppError,
};
use crate::entities::{
    post_tags, post_translations,
    posts::{self, Column},
};
use crate::handlers::post::original_html::{back_up_original_html, BodyTable};
use crate::handlers::post::read::read_handler::{
    PostReadHandler, PostReadHandlerTrait, PostReadResponse,
};
use crate::handlers::tag_helper::create::create_handler::{
    TagCreateHandler, TagCreateHandlerTrait,
};

use super::modify_request::ModifyPostRequest;
use super::translation_match::{plan_translation_saves, TranslationSave};

pub trait PostModifyHandlerTrait {
    fn handle_modify_post(
        &self,
        body: ModifyPostRequest,
        actor_email: Option<String>,
    ) -> impl std::future::Future<Output = Result<Uuid, AppError>>;
}

#[derive(Debug)]
pub struct PostModifyHandler {
    pub db: Arc<DatabaseConnection>,
}

impl PostModifyHandlerTrait for PostModifyHandler {
    #[instrument]
    async fn handle_modify_post(
        &self,
        body: ModifyPostRequest,
        actor_email: Option<String>,
    ) -> Result<Uuid, AppError> {
        let post_read_handler = PostReadHandler {
            db: self.db.clone(),
        };

        let tag_create_handler = TagCreateHandler {
            db: self.db.clone(),
        };

        // Update the category with current row version, if row version is not matched, return error
        self.db
            .as_ref()
            .transaction::<_, Uuid, AppError>(|tx| {
                Box::pin(async move {
                    // 1. Lock the post, then its translations (the order `save_post_translation`
                    // uses too), and decide what happens to every body. A stale editor is told
                    // about the version first, not about the format.
                    let modified_id = body.id;
                    let stored_post = posts::Entity::find_by_id(modified_id)
                        .lock_exclusive()
                        .one(tx)
                        .await?
                        .ok_or(AppError::NotFound)?;
                    if stored_post.row_version != body.row_version {
                        return Err(AppError::Logical("Row version is not matched".to_string()));
                    }
                    let stored_translations = post_translations::Entity::find()
                        .filter(post_translations::Column::PostId.eq(modified_id))
                        .order_by_asc(post_translations::Column::Id)
                        .lock_exclusive()
                        .all(tx)
                        .await?;
                    let post_write = decide_body_write(
                        Some(StoredBody {
                            content: &stored_post.content,
                            content_format: &stored_post.content_format,
                        }),
                        &body.content,
                        body.content_format.as_deref(),
                    )?;
                    let translation_saves = body
                        .translations
                        .as_deref()
                        .map(|requested| plan_translation_saves(requested, &stored_translations))
                        .transpose()?;

                    let mut model = body.into_active_model(post_write);
                    model.last_modified_by = Set(actor_email.clone());
                    model.last_modified_at = Set(Some(generate_vietnam_now()));

                    // 2. Insert new tags
                    let processing_tags: Vec<String> = body.tag_names.unwrap_or_default().clone();
                    let create_tags_response = tag_create_handler
                        .handle_create_tags_in_transaction(processing_tags.clone(), actor_email, tx)
                        .await?;

                    // 2.1. Get existing category
                    let db_post: PostReadResponse =
                        post_read_handler.handle_get_post(modified_id).await?;

                    // 3. Update Category and Tags
                    // 3.1. Delete Tags
                    let lower_case_tags: Vec<String> = processing_tags
                        .clone()
                        .into_iter()
                        .map(|tag| tag.to_lowercase())
                        .collect();
                    let tags_to_delete: Vec<Uuid> = db_post
                        .tags
                        .iter()
                        .filter(|t| !lower_case_tags.contains(&t.name.to_lowercase()))
                        .map(|t| t.id)
                        .collect();
                    if !tags_to_delete.is_empty() {
                        post_tags::Entity::delete_many()
                            .filter(Expr::col(post_tags::Column::PostId).eq(modified_id))
                            .filter(Expr::col(post_tags::Column::TagId).is_in(tags_to_delete))
                            .exec(tx)
                            .await
                            .map_err(AppError::from)?;
                    }

                    // 3.2. Insert post Tags
                    let binded_tag_ids = db_post
                        .tags
                        .iter()
                        .map(|tag| tag.id.to_owned())
                        .collect_vec();
                    let insert_tag_ids = create_tags_response
                        .existing_tag_ids
                        .into_iter()
                        .chain(create_tags_response.new_tag_ids)
                        .filter(|tag_id| !binded_tag_ids.contains(tag_id))
                        .collect::<Vec<Uuid>>();

                    if !insert_tag_ids.is_empty() {
                        let post_tags_to_insert = insert_tag_ids
                            .iter()
                            .map(|tag_id| post_tags::ActiveModel {
                                post_id: Set(body.id),
                                tag_id: Set(tag_id.to_owned()),
                            })
                            .collect::<Vec<post_tags::ActiveModel>>();

                        post_tags::Entity::insert_many(post_tags_to_insert)
                            .exec(tx)
                            .await
                            .map_err(AppError::from)?;
                    }

                    // 3.3. Update the post
                    if post_write == (BodyWrite::Write { backup: true }) {
                        back_up_original_html(tx, BodyTable::Posts, modified_id).await?;
                    }
                    posts::Entity::update_many()
                        .set(model)
                        .filter(Expr::col(Column::Id).eq(modified_id))
                        .exec(tx)
                        .await
                        .map_err(AppError::from)?;

                    // 4. Update Translations
                    if let Some(translation_saves) = translation_saves {
                        save_translations(tx, modified_id, &stored_translations, translation_saves)
                            .await?;
                    }

                    Ok(modified_id)
                })
            })
            .await
            .map_err(AppError::from)
    }
}

/// Writes the planned translations. A stored translation that the request leaves out is
/// deleted.
async fn save_translations(
    tx: &DatabaseTransaction,
    post_id: Uuid,
    stored: &[post_translations::Model],
    saves: Vec<TranslationSave>,
) -> Result<(), AppError> {
    let kept: Vec<Uuid> = saves.iter().filter_map(|save| save.stored_id).collect();
    let deleted: Vec<Uuid> = stored
        .iter()
        .map(|row| row.id)
        .filter(|id| !kept.contains(id))
        .collect();
    if !deleted.is_empty() {
        post_translations::Entity::delete_many()
            .filter(post_translations::Column::Id.is_in(deleted))
            .exec(tx)
            .await?;
    }
    for save in saves {
        let mut model = save.model;
        model.post_id = Set(post_id);
        match save.stored_id {
            Some(id) => {
                if save.backup {
                    back_up_original_html(tx, BodyTable::PostTranslations, id).await?;
                }
                post_translations::Entity::update(model).exec(tx).await?;
            }
            None => {
                post_translations::Entity::insert(model).exec(tx).await?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(unused_imports, dead_code)]
mod tests {
    // Tests for `PostModifyHandler` are temporarily disabled during the move.
    // The original test fixture `application_core::commands::post::test` is
    // gated by `#[cfg(test)]` on the `application_core` crate and is therefore
    // not visible from `domain_posts`'s test build. The handler is exercised
    // end-to-end through the HTTP adapter tests in `apps/api/test_helpers`.
    fn _placeholder() {
        use std::sync::Arc;
        let _ = Arc::new(());
    }
}

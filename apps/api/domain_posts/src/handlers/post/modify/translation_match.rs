//! Decides which stored row each translation of a `PUT /posts` request saves to.

use std::collections::HashSet;

use sea_orm::{ActiveValue::Unchanged, NotSet};
use uuid::Uuid;

use super::modify_request::ModifyPostTranslationRequest;
use crate::domain::{
    content_format::{decide_body_write, BodyWrite, StoredBody},
    error::AppError,
};
use crate::entities::post_translations;

/// One translation, ready to write.
#[derive(Debug)]
pub(super) struct TranslationSave {
    /// The row to update; `None` inserts a new one.
    pub stored_id: Option<Uuid>,
    pub model: post_translations::ActiveModel,
    /// Copy the stored HTML to `original_html` first.
    pub backup: bool,
}

/// Matches every requested translation to its stored row and applies the write rule.
/// `stored` holds the post's translations, lowest `id` first.
///
/// An item with an `id` saves to that row, which must belong to the post. An item without
/// one saves to the first row of the same language, ignoring case, that no other item claims
/// by `id`; inserting a second row instead would delete the first one and its backup. A post
/// may already hold two rows of one language: both save when both are sent with their `id`.
/// Two items that end up at the same row are refused, because one text would be lost. The
/// same goes for two items without `id` in one new language: they name the same new row.
pub(super) fn plan_translation_saves(
    requested: &[ModifyPostTranslationRequest],
    stored: &[post_translations::Model],
) -> Result<Vec<TranslationSave>, AppError> {
    let claimed_ids: HashSet<Uuid> = requested.iter().filter_map(|item| item.id).collect();
    let mut taken_ids = HashSet::new();
    let mut new_languages = HashSet::new();
    let mut saves = Vec::with_capacity(requested.len());
    for item in requested {
        let row = find_stored_row(item, stored, &claimed_ids)?;
        let is_first = match row {
            Some(row) => taken_ids.insert(row.id),
            None => new_languages.insert(item.language_code.to_lowercase()),
        };
        if !is_first {
            return Err(refusal(format!(
                "two translations for language '{}' would save to the same row",
                item.language_code
            )));
        }
        saves.push(plan_save(item, row)?);
    }
    Ok(saves)
}

fn find_stored_row<'a>(
    item: &ModifyPostTranslationRequest,
    stored: &'a [post_translations::Model],
    claimed_ids: &HashSet<Uuid>,
) -> Result<Option<&'a post_translations::Model>, AppError> {
    let Some(id) = item.id else {
        let language = item.language_code.to_lowercase();
        return Ok(stored
            .iter()
            .filter(|row| !claimed_ids.contains(&row.id))
            .find(|row| row.language_code.to_lowercase() == language));
    };
    match stored.iter().find(|row| row.id == id) {
        Some(row) => Ok(Some(row)),
        None => Err(refusal(format!(
            "translation {id} does not belong to this post"
        ))),
    }
}

fn plan_save(
    item: &ModifyPostTranslationRequest,
    row: Option<&post_translations::Model>,
) -> Result<TranslationSave, AppError> {
    let stored_body = row.map(|row| StoredBody {
        content: &row.content,
        content_format: &row.content_format,
    });
    let write = decide_body_write(stored_body, &item.content, item.content_format.as_deref())?;
    let mut model = item.into_active_model(write);
    if let Some(row) = row {
        model.id = Unchanged(row.id);
        if item.id.is_none() {
            // Matched by language, ignoring case: the stored code stays.
            model.language_code = NotSet;
        }
    }
    Ok(TranslationSave {
        stored_id: row.map(|row| row.id),
        model,
        backup: write == (BodyWrite::Write { backup: true }),
    })
}

fn refusal(message: String) -> AppError {
    AppError::Validation("translations".to_string(), message)
}

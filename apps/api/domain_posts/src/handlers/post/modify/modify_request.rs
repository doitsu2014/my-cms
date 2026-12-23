use crate::domain::content_format::{BodyWrite, ContentFormat};
use crate::domain::extensions::StringExtension;
use crate::entities::{post_translations, posts::ActiveModel};
use sea_orm::{prelude::Uuid, ActiveValue, NotSet, Set};
use serde::{Deserialize, Serialize};

/// The `content` and `content_format` columns of a save: both unset on `Keep`, so the
/// statement leaves the stored bytes alone.
pub(crate) fn body_columns(
    content: &str,
    write: BodyWrite,
) -> (ActiveValue<String>, ActiveValue<String>) {
    match write {
        BodyWrite::Keep => (NotSet, NotSet),
        BodyWrite::Write { .. } => (
            Set(content.to_owned()),
            Set(ContentFormat::Markdown.as_str().to_owned()),
        ),
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModifyPostTranslationRequest {
    pub id: Option<Uuid>,
    pub title: String,
    pub language_code: String,
    pub preview_content: Option<String>,
    pub content: String,
    /// Required (`markdown`) when `content` changes; see `domain::content_format`.
    pub content_format: Option<String>,
}

impl ModifyPostTranslationRequest {
    pub fn into_active_model(&self, write: BodyWrite) -> post_translations::ActiveModel {
        let (content, content_format) = body_columns(&self.content, write);
        post_translations::ActiveModel {
            id: Set(self.id.unwrap_or_else(Uuid::new_v4)),
            title: Set(self.title.to_owned()),
            slug: Set(self.title.to_slug()),
            language_code: Set(self.language_code.to_owned()),
            preview_content: match self.preview_content {
                Some(ref preview_content_unwrapped) => Set(preview_content_unwrapped.to_owned()),
                None => Set("".to_string()),
            },
            content,
            content_format,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModifyPostRequest {
    pub id: Uuid,
    pub title: String,
    pub preview_content: Option<String>,
    pub content: String,
    /// Required (`markdown`) when `content` changes; see `domain::content_format`.
    pub content_format: Option<String>,
    pub published: bool,
    pub category_id: Uuid,
    pub row_version: i32,
    pub tag_names: Option<Vec<String>>,
    pub thumbnail_paths: Vec<String>,
    pub translations: Option<Vec<ModifyPostTranslationRequest>>,
}

impl ModifyPostRequest {
    pub fn into_active_model(&self, write: BodyWrite) -> ActiveModel {
        let (content, content_format) = body_columns(&self.content, write);
        ActiveModel {
            title: Set(self.title.to_owned()),
            slug: Set(self.title.to_slug().to_owned()),
            preview_content: Set(self.preview_content.to_owned()),
            content,
            content_format,
            category_id: Set(self.category_id.to_owned()),
            row_version: Set(self.row_version + 1),
            thumbnail_paths: Set(self.thumbnail_paths.to_owned()),
            published: Set(self.published),
            ..Default::default()
        }
    }
}

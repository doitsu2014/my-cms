//! Post translation use cases: `save` stores a translation produced by an MCP
//! client after `translation_validator` checks it against the source post.

mod markdown_limits;
mod raw_html;
pub mod save;
pub mod translation_validator;

pub use save::{save_post_translation, SavePostTranslationRequest, SavedPostTranslation};
pub use translation_validator::validate_translation;

//! Post translation use cases: `save` stores a translation produced by an MCP
//! client after `translation_validator` checks it against the source post.

pub mod save;
pub mod translation_validator;

pub use save::{save_post_translation, SavePostTranslationRequest, SavedPostTranslation};
pub use translation_validator::{
    count_paragraph_tags, validate_html_structure, validate_paragraph_coverage,
};

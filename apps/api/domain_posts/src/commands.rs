//! The operations other domains may call (R5). `domain_mcp` imports only this module.

pub use crate::domain::error::AppError;
pub use crate::entities::translation_jobs::Model as TranslationJob;
pub use crate::handlers::category::create::create_handler::{
    CategoryCreateHandler, CategoryCreateHandlerTrait,
};
pub use crate::handlers::category::create::create_request::CreateCategoryRequest;
pub use crate::handlers::category::modify::modify_handler::{
    CategoryModifyHandler, CategoryModifyHandlerTrait,
};
pub use crate::handlers::category::modify::modify_request::ModifyCategoryRequest;
pub use crate::handlers::category::read::{CategoryReadHandler, CategoryReadHandlerTrait};
pub use crate::handlers::post::create::{
    CreatePostRequest, PostCreateHandler, PostCreateHandlerTrait,
};
pub use crate::handlers::post::modify::{
    ModifyPostRequest, PostModifyHandler, PostModifyHandlerTrait,
};
pub use crate::handlers::post::read::{PostReadHandler, PostReadHandlerTrait};
pub use crate::handlers::post::translate::jobs::{get_translation_job, start_translation_job};
pub use crate::handlers::post::translate::save::{
    save_post_translation, SavePostTranslationRequest, SavedPostTranslation,
};
pub use crate::handlers::tag_helper::{create_standalone_tag, rename_standalone_tag};

//! Application-layer command handlers for the post domain.
//!
//! Each submodule owns the application logic for one slice of the post
//! domain: `post` (CRUD + translation), `category` (CRUD on categories and
//! their tags/translations), and `tag_helper` (local tag operations owned by
//! the post domain).

pub mod category;
pub mod post;
pub mod tag_helper;

#[cfg(test)]
pub(crate) mod test;

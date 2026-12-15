//! Public OAuth facade: configuration, scope and lifetime constants, migrations.

pub use crate::domain::config::{mutation_policy, OAuthConfig, OAuthConfigError};
pub use crate::domain::config::{ACCESS_TTL_SECS, CODE_TTL_SECS, REFRESH_TTL_SECS};
pub use crate::domain::config::{SCOPE_CMS_API, SCOPE_MCP_READ};
pub use crate::migrations;

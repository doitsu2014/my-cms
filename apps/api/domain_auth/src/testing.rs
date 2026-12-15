//! Test-only store surface (R4), behind the `test-support` feature.

pub use crate::infra::oauth_store::{consume_code, consume_refresh, insert_access, insert_client};
pub use crate::infra::oauth_store::{ensure_first_party_client, FIRST_PARTY_CLIENT_ID};
pub use crate::infra::oauth_store::{insert_code, insert_refresh, invalidate_all, lookup_access};
pub use crate::infra::oauth_store::{list_grants, revoke_grant, touch_last_used, GrantRow};
pub use crate::infra::oauth_store::{purge_expired, revoke_presented, verify_access_token};
pub use crate::infra::oauth_store::{AccessRecord, NewCode, TokenGrant};

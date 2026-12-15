//! OAuth handlers: code issue, token exchange and rotation, registration, revocation
//! and access-token verification.

pub mod authorize;
pub mod grants;
pub mod register;
pub mod revoke;
pub mod token;
pub mod verify;

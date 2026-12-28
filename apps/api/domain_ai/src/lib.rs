//! AI autocomplete domain: provider settings, encrypted credentials, shared rate limiting and
//! one-sentence suggestion generation. The gateway composes it through `DomainService`.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod api;
pub mod domain;
pub mod entities;
pub mod handlers;
pub mod infra;
pub mod migrations;
pub mod migrations_cli;
pub mod ports;
pub mod service;

#[cfg(test)]
mod integration_tests;

pub use api::{routes, routes_with_state};
pub use domain::config::{AiConfig, AiConfigState};
pub use domain::error::AiError;
pub use handlers::rotate_credentials::{
    rotate_credentials, RotateCredentialsError, RotationReport,
};
pub use handlers::AiApiState;
pub use service::DomainAiService;

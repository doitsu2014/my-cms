//! AI autocomplete domain: provider settings, encrypted credentials, shared rate limiting and
//! one-sentence suggestion generation. The gateway composes it through `DomainService`.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod domain;
pub mod entities;
pub mod infra;
pub mod migrations;
pub mod migrations_cli;
pub mod ports;
pub mod service;

#[cfg(test)]
mod integration_tests;

pub use domain::config::{AiConfig, AiConfigState};
pub use domain::error::AiError;
pub use service::DomainAiService;

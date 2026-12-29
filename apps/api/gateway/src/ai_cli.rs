//! Operator CLI for AI provider credential rotation:
//! `my-cms-api ai rotate-credentials`.
//!
//! Moves the stored provider key to the one key in `CMS_ENCRYPTION_KEY_FILE`. The old AI keys
//! come from the transition settings `AI_ENCRYPTION_KEY_*` and `AI_PREVIOUS_ENCRYPTION_KEY_*`.
//! Reads `DATABASE_URL` too. Failures print only stable secret-free reason codes and never
//! modify the database.

use std::env;
use std::process::ExitCode;

use domain_ai::{rotate_credentials, AiConfig, RotateCredentialsError};
use sea_orm::Database;

const USAGE: &str = "Usage: my-cms-api ai rotate-credentials";

pub async fn handle_args(args: &[String]) -> ExitCode {
    match args {
        [verb] if verb == "rotate-credentials" => run().await,
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> ExitCode {
    let config = AiConfig::load(
        crate::env_lookup,
        &crate::effective_bind_host(crate::env_lookup),
    );
    let Some(key_ring) = config.key_ring() else {
        eprintln!("rotate-credentials failed: AI_KEY_UNAVAILABLE");
        return ExitCode::FAILURE;
    };

    let database_url = match env::var("DATABASE_URL") {
        Ok(value) if !value.is_empty() => value,
        _ => {
            eprintln!("rotate-credentials failed: DATABASE_URL_MISSING");
            return ExitCode::FAILURE;
        }
    };
    let conn = match Database::connect(&database_url).await {
        Ok(conn) => conn,
        Err(_) => {
            eprintln!("rotate-credentials failed: DATABASE_UNAVAILABLE");
            return ExitCode::FAILURE;
        }
    };

    match rotate_credentials(&conn, key_ring).await {
        Ok(report) => {
            println!("{}", report.summary());
            ExitCode::SUCCESS
        }
        Err(RotateCredentialsError::DatabaseUnavailable) => {
            eprintln!("rotate-credentials failed: DATABASE_ERROR");
            ExitCode::FAILURE
        }
        Err(RotateCredentialsError::CredentialUnreadable) => {
            eprintln!("rotate-credentials failed: CREDENTIAL_UNREADABLE");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unknown_arguments_print_usage_and_fail() {
        for args in [
            vec![],
            vec!["rotate".to_string()],
            vec!["rotate-credentials".to_string(), "extra".to_string()],
        ] {
            assert_eq!(handle_args(&args).await, ExitCode::FAILURE);
        }
    }
}

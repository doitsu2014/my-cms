//! OpenTelemetry + tracing initialisation for the post domain. Mirrors the
//! legacy `apps/api/src/bin/my-cms-api.rs` lines 70–89. When the post
//! domain runs standalone (its `bin` target) or is composed behind the
//! gateway, the same initialisation is used so behavior is identical.

use init_tracing_opentelemetry::{Guard, LogTimer, TracingConfig};
use tracing_subscriber::layer::SubscriberExt;

/// The text format the pre-0.44 `init_subscribers` / `build_logger_text` produced:
/// pretty with file, line, thread names and span NEW/CLOSE events in debug builds, JSON in
/// release builds, uptime timer in both; level filter from `RUST_LOG` / `OTEL_LOG_LEVEL`
/// (default `info`) plus `otel::tracing=trace` (the crate defaults).
fn tracing_config() -> TracingConfig {
    TracingConfig::default()
        .with_file_names(cfg!(debug_assertions))
        .with_line_numbers(cfg!(debug_assertions))
        .with_thread_names(cfg!(debug_assertions))
        .with_timer(LogTimer::Uptime)
}

/// Initialise tracing + OpenTelemetry when `ENABLED_OTLP_EXPORTER=true`.
/// Returns `Some(Guard)` so the caller can keep the guard alive for
/// the lifetime of the process. When OTLP export is disabled returns
/// `None` and the caller can install a plain text subscriber instead.
pub fn init() -> Option<Guard> {
    let enabled = std::env::var("ENABLED_OTLP_EXPORTER")
        .unwrap_or_else(|_| "false".to_string())
        .parse::<bool>()
        .unwrap_or(false);
    if enabled {
        tracing_config().init_subscriber().ok()
    } else {
        None
    }
}

/// Install a plain-text tracing subscriber. Used when
/// `ENABLED_OTLP_EXPORTER` is false.
pub fn init_text_logging() {
    let config = tracing_config();
    let subscriber = tracing_subscriber::registry()
        .with(config.build_filter_layer().unwrap_or_default())
        .with(config.build_layer().ok());
    let _ = tracing::subscriber::set_global_default(subscriber);
}

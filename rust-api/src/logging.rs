use std::{env, sync::OnceLock};

use tracing_subscriber::EnvFilter;

const MAX_REVISION_LEN: usize = 128;

/// Non-secret build identity for health, metrics and startup logs.
pub(crate) fn build_revision() -> &'static str {
    static REVISION: OnceLock<String> = OnceLock::new();
    REVISION
        .get_or_init(|| {
            let candidate = env::var("ARIMA_BUILD_REVISION")
                .ok()
                .or_else(|| option_env!("ARIMA_BUILD_REVISION").map(str::to_owned));
            candidate
                .map(|value| value.trim().to_owned())
                .filter(|value| {
                    !value.is_empty()
                        && value.len() <= MAX_REVISION_LEN
                        && value.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric()
                                || matches!(byte, b'-' | b'_' | b'.' | b':' | b'/')
                        })
                })
                .unwrap_or_else(|| "unknown".to_owned())
        })
        .as_str()
}

/// Initialize structured logging. JSON is the default for services; set
/// `ARIMA_LOG_FORMAT=text` for developer-friendly output. Request headers,
/// authorization tokens and request bodies are never logged.
pub(crate) fn init(service: &'static str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let format = env::var("ARIMA_LOG_FORMAT").unwrap_or_else(|_| "json".to_owned());
    let result = match format.as_str() {
        "text" | "pretty" => tracing_subscriber::fmt().with_env_filter(filter).try_init(),
        _ => tracing_subscriber::fmt()
            .json()
            .flatten_event(true)
            .with_current_span(false)
            .with_span_list(false)
            .with_env_filter(filter)
            .try_init(),
    };
    if result.is_err() {
        eprintln!("tracing subscriber was already initialized");
    }
    tracing::info!(
        service,
        version = env!("CARGO_PKG_VERSION"),
        revision = build_revision(),
        log_format = %format,
        "logging initialized"
    );
}

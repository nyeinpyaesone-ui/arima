//! PostgreSQL connection pool helpers for the ARIMA Rust API.
//!
//! This module is intentionally not yet wired into `main.rs` (the composition root
//! owns pool creation inline today). It is provided as a reusable, convention-following
//! scaffolding module so future callers can centralize SQLx pool setup.
//!
//! Non-negotiables honored here:
//! - Pool size is bounded (`max_connections`).
//! - Acquire timeout is bounded.
//! - Connection URLs are read from env, never hardcoded.
//! - No floating-point for money (not applicable at the pool layer).
//! - `connect_lazy` is used to match `main.rs` (no eager connection at startup).

use std::time::Duration;

use sqlx::{PgPool, postgres::PgPoolOptions};

/// Default pool size, matching `main.rs::DATABASE_MAX_CONNECTIONS`.
pub(crate) const DEFAULT_MAX_CONNECTIONS: u32 = 10;

/// Default acquire timeout, matching `main.rs`.
pub(crate) const DEFAULT_ACQUIRE_TIMEOUT_SECS: u64 = 5;

/// Build a `PgPool` from a database URL with ARIMA's standard bounds.
///
/// Returns a `sqlx::Error` if the URL cannot be parsed or the initial lazy
/// handle cannot be constructed. The pool does not open a real connection
/// until the first `acquire()` — callers that want eager validation should
/// call `pool.acquire().await` after this returns.
pub(crate) fn connect_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(DEFAULT_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(DEFAULT_ACQUIRE_TIMEOUT_SECS))
        .connect_lazy(database_url)
}

/// Read the primary database URL from `RUST_DATABASE_URL` (or `DATABASE_URL`),
/// mirroring `main.rs` startup validation.
pub(crate) fn primary_database_url() -> Result<String, std::io::Error> {
    let url = std::env::var("RUST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "RUST_DATABASE_URL or DATABASE_URL must be configured",
            )
        })?;
    if url.trim().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "database URL must not be empty",
        ));
    }
    Ok(url)
}

/// Read the optional AI least-privilege database URL from `ARIMA_DB_AI_URL`.
/// Returns `None` when unset (AI tools then run on the runtime pool).
pub(crate) fn ai_database_url() -> Option<String> {
    std::env::var("ARIMA_DB_AI_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Snapshot and restore a single env var around a closure, so parallel
    /// tests mutating process-global environment do not race with each other
    /// or leave state for other test modules.
    fn with_env_var<F>(key: &str, set: Option<&str>, f: F)
    where
        F: FnOnce(),
    {
        let prior = std::env::var(key).ok();
        match set {
            Some(v) => unsafe {
                std::env::set_var(key, v);
            },
            None => unsafe {
                std::env::remove_var(key);
            },
        }
        f();
        match prior {
            Some(v) => unsafe {
                std::env::set_var(key, v);
            },
            None => unsafe {
                std::env::remove_var(key);
            },
        }
    }

    #[test]
    fn primary_database_url_missing_returns_io_not_found() {
        // Unset both vars; expect NotFound, not a panic.
        with_env_var("RUST_DATABASE_URL", None, || {
            with_env_var("DATABASE_URL", None, || {
                let err = primary_database_url().unwrap_err();
                assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
            });
        });
    }

    #[test]
    fn ai_database_url_none_when_unset() {
        with_env_var("ARIMA_DB_AI_URL", None, || {
            assert_eq!(ai_database_url(), None);
        });
    }

    #[test]
    fn ai_database_url_returns_configured_value() {
        with_env_var(
            "ARIMA_DB_AI_URL",
            Some("postgres://arima_ai:pw@db:5432/arima_dev"),
            || {
                assert_eq!(
                    ai_database_url(),
                    Some("postgres://arima_ai:pw@db:5432/arima_dev".to_owned())
                );
            },
        );
    }

    #[test]
    fn primary_database_url_empty_returns_invalid_input() {
        with_env_var("RUST_DATABASE_URL", Some(""), || {
            let err = primary_database_url().unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        });
    }
}

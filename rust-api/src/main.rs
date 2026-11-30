use std::{env, net::SocketAddr};

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Default)]
struct AppState {
    database: Option<PgPool>,
}

#[derive(Serialize)]
struct ServiceInfo {
    name: &'static str,
    version: &'static str,
    status: &'static str,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn root() -> Json<ServiceInfo> {
    Json(ServiceInfo {
        name: "ARIMA Operations Platform API",
        version: APP_VERSION,
        status: "foundation",
    })
}

async fn liveness() -> Json<Health> {
    Json(Health { status: "alive" })
}

async fn readiness(State(state): State<AppState>) -> impl IntoResponse {
    if let Some(pool) = state.database.as_ref() {
        if pool.acquire().await.is_err() {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(Health { status: "not_ready" }));
        }
    }

    (StatusCode::OK, Json(Health { status: "ready" }))
}

fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/health/live", get(liveness))
        .route("/health/ready", get(readiness))
        .with_state(state)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let database = match env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => Some(
            PgPoolOptions::new()
                .max_connections(10)
                .connect_lazy(&url)?,
        ),
        _ => None,
    };
    let state = AppState { database };

    let port = env::var("PORT")
        .unwrap_or_else(|_| "10000".to_owned())
        .parse::<u16>()?;
    let address = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = TcpListener::bind(address).await?;

    tracing::info!(%address, "ARIMA Rust API starting");
    axum::serve(listener, app(state)).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn health_handlers_return_expected_status_payloads() {
        let live = liveness().await;
        assert_eq!(live.0.status, "alive");

        let ready = readiness(State(AppState::default())).await.into_response();
        assert_eq!(ready.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn root_reports_the_rust_api_identity() {
        let response = root().await;
        assert_eq!(response.0.name, "ARIMA Operations Platform API");
        assert_eq!(response.0.version, APP_VERSION);
    }
}

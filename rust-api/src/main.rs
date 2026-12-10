mod auth;
mod ai_agent;
mod ai_provider;
mod ai_tools;
mod commerce;
mod contract;
mod domain;
mod erp_extensions;
mod finance;
mod finance_integrity;
mod finance_ops;
mod finance_reports;
mod finance_statement_reports;
mod fulfillment;
mod inventory;
mod invoice_posting;
mod operations;
mod org_inventory_setup;
mod pos;
mod pos_close;
mod procurement;
mod settlement;
mod supplier_advances;
mod stock_ops;
mod treasury;

use std::{env, net::SocketAddr};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse},
    routing::get,
};
use serde::Serialize;
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Default)]
pub(crate) struct AppState {
    pub(crate) database: Option<PgPool>,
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

async fn preview() -> Html<&'static str> {
    Html(include_str!("../../web/index.html"))
}

async fn preview_styles() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../web/styles.css"),
    )
}

async fn preview_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/app.js"),
    )
}

async fn liveness() -> Json<Health> {
    Json(Health { status: "alive" })
}

async fn readiness(State(state): State<AppState>) -> impl IntoResponse {
    let Some(pool) = state.database.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Health {
                status: "not_ready",
            }),
        );
    };

    if sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await
        .is_ok_and(|value| value == 1)
    {
        (StatusCode::OK, Json(Health { status: "ready" }))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Health {
                status: "not_ready",
            }),
        )
    }
}

async fn current_user(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(pool) = state.database.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"detail":"database is not configured"})),
        );
    };
    let authorization = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    match auth::authenticate(authorization, pool).await {
        Ok(principal) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "user_id": principal.user_id.to_string(),
                "tenant_id": principal.tenant_id.to_string(),
                "permissions": principal.permissions,
            })),
        ),
        Err(auth::AuthError::Configuration) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"detail":"OIDC authentication is not configured"})),
        ),
        Err(auth::AuthError::InvalidToken) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"detail":"Invalid access token"})),
        ),
        Err(auth::AuthError::Database) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"detail":"identity store unavailable"})),
        ),
    }
}

fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/app/", get(preview))
        .route("/app/styles.css", get(preview_styles))
        .route("/app/app.js", get(preview_script))
        .route("/health/live", get(liveness))
        .route("/health/ready", get(readiness))
        .route("/api/v1/me", get(current_user))
        .nest(
            "/api/v1",
            Router::new()
                .merge(ai_agent::routes())
                .merge(finance::routes())
                .merge(invoice_posting::routes())
                .merge(settlement::routes())
                .merge(supplier_advances::routes())
                .merge(inventory::routes())
                .merge(procurement::routes())
                .merge(operations::routes())
                .merge(commerce::routes())
                .merge(stock_ops::routes())
                .merge(treasury::routes())
                .merge(finance_ops::routes())
                .merge(finance_reports::routes())
                .merge(finance_statement_reports::routes())
                .merge(finance_integrity::routes())
                .merge(org_inventory_setup::routes())
                .merge(pos::routes())
                .merge(pos_close::routes())
                .merge(fulfillment::routes())
                .merge(erp_extensions::routes()),
        )
        .with_state(state)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let database_url = env::var("RUST_DATABASE_URL")
        .or_else(|_| env::var("DATABASE_URL"))
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "RUST_DATABASE_URL or DATABASE_URL must be configured",
            )
        })?;
    if database_url.trim().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "database URL must not be empty",
        )
        .into());
    }

    let database = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_lazy(&database_url)?;
    let state = AppState {
        database: Some(database),
    };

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

    #[test]
    fn browser_preview_assets_are_embedded_and_linked() {
        let html = include_str!("../../web/index.html");
        let css = include_str!("../../web/styles.css");
        let javascript = include_str!("../../web/app.js");

        assert!(html.contains("./styles.css"));
        assert!(html.contains("./app.js"));
        assert!(html.contains("id=\"api-state\""));
        assert!(html.contains("id=\"procurement-view\""));
        assert!(html.contains("id=\"procurement-connect-form\""));
        assert!(html.contains("id=\"sales-view\""));
        assert!(html.contains("id=\"sales-connect-form\""));
        assert!(html.contains("id=\"sales-return-form\""));
        assert!(html.contains("id=\"purchase-return-form\""));
        assert!(html.contains("id=\"sales-return-source\""));
        assert!(html.contains("id=\"sales-return-line\""));
        assert!(html.contains("id=\"purchase-return-source\""));
        assert!(html.contains("id=\"purchase-return-line\""));
        assert!(html.contains("id=\"ai-view\""));
        assert!(html.contains("id=\"ai-agent-form\""));
        assert!(javascript.contains("/ai/agent/runs"));
        assert!(html.contains("id=\"finance-view\""));
        assert!(html.contains("id=\"finance-connect-form\""));
        assert!(html.contains("id=\"finance-sales-invoice-form\""));
        assert!(html.contains("id=\"finance-supplier-invoice-form\""));
        assert!(html.contains("id=\"finance-customer-receipt-form\""));
        assert!(html.contains("id=\"finance-supplier-payment-form\""));
        assert!(html.contains("id=\"finance-sales-invoice-post-form\""));
        assert!(html.contains("id=\"finance-supplier-invoice-post-form\""));
        assert!(html.contains("id=\"finance-customer-receipt-post-form\""));
        assert!(html.contains("id=\"finance-supplier-payment-post-form\""));
        assert!(html.contains("id=\"finance-sales-invoice-post-id\""));
        assert!(html.contains("id=\"finance-supplier-invoice-post-id\""));
        assert!(html.contains("id=\"finance-customer-receipt-post-id\""));
        assert!(html.contains("id=\"finance-supplier-payment-post-id\""));
        assert!(html.contains("id=\"finance-customer-receipt-invoice\""));
        assert!(html.contains("id=\"finance-supplier-payment-invoice\""));
        assert!(html.contains("id=\"sales-disconnect\""));
        assert!(html.contains("id=\"customer-form\""));
        assert!(html.contains("id=\"sales-order-form\""));
        assert!(html.contains("id=\"shipment-form\""));
        assert!(javascript.contains("/sales/orders"));
        assert!(javascript.contains("/fulfillment/shipments"));
        assert!(javascript.contains("/sales/returns"));
        assert!(javascript.contains("/procurement/returns"));
        assert!(javascript.contains("bindReturnDraftForm"));
        assert!(javascript.contains("loadSalesReturnLines"));
        assert!(javascript.contains("loadPurchaseReturnLines"));
        assert!(javascript.contains("salesShipmentCache = shipments"));
        assert!(javascript.contains("goodsReceiptCache = receipts"));
        assert!(javascript.contains("/sales/invoices"));
        assert!(javascript.contains("/finance/customer-receipts"));
        assert!(javascript.contains("/finance/supplier-payments"));
        assert!(javascript.contains("bindFinanceDraftForm"));
        assert!(javascript.contains("bindFinancePostingForm"));
        assert!(javascript.contains("Reconnect to load tenant options"));
        assert!(javascript.contains("#finance-customer-receipt-post-form"));
        assert!(javascript.contains("/accounting/accounts"));
        assert!(javascript.contains("/accounting/periods"));
        assert!(javascript.contains("/treasury/bank-accounts"));
        assert!(javascript.contains("finance-sales-invoice-post-id"));
        assert!(javascript.contains("finance-customer-receipt-invoice"));
        assert!(javascript.contains("data-finance-document"));
        assert!(javascript.contains("data-finance-bank"));
        assert!(javascript.contains("allocations: [{ invoice_id"));
        assert!(javascript.contains("Idempotency-Key") || javascript.contains("idempotencyKey"));
        assert!(javascript.contains("/finance/supplier-invoices"));
        assert!(javascript.contains("/procurement/goods-receipts"));
        assert!(javascript.contains("Idempotency-Key"));
        assert!(css.contains(".app-shell"));
        assert!(javascript.contains("/health/ready"));
    }

    #[tokio::test]
    async fn browser_preview_routes_render_expected_content_types() {
        let response = preview().await.into_response();
        assert_eq!(response.status(), StatusCode::OK);

        let css = preview_styles().await.into_response();
        assert_eq!(css.status(), StatusCode::OK);
        assert_eq!(
            css.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/css; charset=utf-8"
        );

        let javascript = preview_script().await.into_response();
        assert_eq!(javascript.status(), StatusCode::OK);
        assert_eq!(
            javascript.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/javascript; charset=utf-8"
        );
    }

    #[tokio::test]
    async fn liveness_is_independent_of_database_availability() {
        let live = liveness().await;
        assert_eq!(live.0.status, "alive");
    }

    #[tokio::test]
    async fn readiness_fails_closed_without_a_database() {
        let response = readiness(State(AppState::default())).await.into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn readiness_requires_a_successful_postgres_query() {
        let url = env::var("RUST_DATABASE_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .expect("Rust CI must provide a PostgreSQL test database");
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("PostgreSQL test service must accept connections");
        let response = readiness(State(AppState {
            database: Some(pool),
        }))
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn root_preserves_the_existing_api_identity_contract() {
        let response = root().await;
        assert_eq!(response.0.name, "ARIMA Operations Platform API");
        assert_eq!(response.0.version, APP_VERSION);
        assert_eq!(response.0.status, "foundation");
    }
}

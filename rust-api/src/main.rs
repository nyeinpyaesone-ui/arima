mod ai_agent;
mod ai_provider;
mod ai_tools;
mod ap_payment_controls;
mod auth;
mod budget;
mod collections;
mod commerce;
mod contract;
mod credit;
#[allow(dead_code)]
mod db;
mod domain;
mod domain_events;
mod erp_common;
mod finance;
mod finance_integrity;
mod finance_ops;
mod finance_reports;
mod finance_statement_reports;
mod fulfillment;
mod human_resources;
mod human_rs;
mod integrations_outbox_admin;
mod inventory;
mod invoice_posting;
mod logging;
mod manufacturing;
mod manufacturing_planning;
mod observability;
mod operations;
mod org_inventory_setup;
mod outbox;
mod pos;
mod pos_close;
mod procurement;
mod request_context;
mod sales_crm;
mod settlement;
mod stock_ops;
mod supplier_advances;
#[cfg(test)]
mod test_support;
mod treasury;
mod validation;

use std::{env, net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    middleware,
    response::{Html, IntoResponse},
    routing::get,
};
use serde::Serialize;
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::{net::TcpListener, time::timeout};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const DATABASE_MAX_CONNECTIONS: u32 = 10;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) database: Option<PgPool>,
    pub(crate) ai_database: Option<PgPool>,
    pub(crate) metrics: Arc<observability::Metrics>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            database: None,
            ai_database: None,
            metrics: Arc::new(observability::Metrics::default()),
        }
    }
}

#[derive(Serialize)]
struct ServiceInfo {
    name: &'static str,
    version: &'static str,
    status: &'static str,
    revision: &'static str,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
    revision: &'static str,
}

fn health(status: &'static str) -> Health {
    Health {
        status,
        version: APP_VERSION,
        revision: logging::build_revision(),
    }
}

async fn root() -> Json<ServiceInfo> {
    Json(ServiceInfo {
        name: "ARIMA Operations Platform API",
        version: APP_VERSION,
        status: "foundation",
        revision: logging::build_revision(),
    })
}

async fn preview() -> Html<&'static str> {
    Html(include_str!("../../web/index.html"))
}

async fn preview_styles() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        include_str!("../../web/styles.css"),
    )
}

async fn preview_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        include_str!("../../web/app.js"),
    )
}

async fn robots() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "User-Agent: *\nDisallow: /\n",
    )
}

async fn app_redirect(uri: Uri) -> impl IntoResponse {
    let location = match uri.query() {
        Some(query) => format!("/app/?{query}"),
        None => "/app/".to_owned(),
    };
    (
        StatusCode::MOVED_PERMANENTLY,
        [(header::LOCATION, location)],
    )
}

#[derive(Serialize)]
struct AuthConfig {
    issuer: Option<String>,
    client_id: Option<String>,
}

/// Same-origin public runtime configuration for the embedded preview.
/// Returns only public OIDC values ({issuer, client_id}); each is null when
/// its environment variable is unset, in which case the browser preview
/// falls back to paste-token connection.
async fn auth_config() -> Json<AuthConfig> {
    Json(AuthConfig {
        issuer: auth::configured_issuer().ok(),
        client_id: env::var("ARIMA_OIDC_CLIENT_ID")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
    })
}

async fn liveness() -> Json<Health> {
    Json(health("alive"))
}

async fn startup() -> Json<Health> {
    Json(health("started"))
}

async fn readiness(State(state): State<AppState>) -> impl IntoResponse {
    let Some(pool) = state.database.as_ref() else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(health("not_ready")));
    };

    if timeout(
        Duration::from_secs(2),
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool),
    )
    .await
    .is_ok_and(|result| result.is_ok_and(|value| value == 1))
    {
        (StatusCode::OK, Json(health("ready")))
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, Json(health("not_ready")))
    }
}

async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    let database_ready = match state.database.as_ref() {
        Some(pool) => timeout(
            Duration::from_secs(2),
            sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool),
        )
        .await
        .is_ok_and(|result| result.is_ok_and(|value| value == 1)),
        None => false,
    };
    let pool_connections = state.database.as_ref().map(|pool| {
        (
            pool.size(),
            pool.num_idle() as u32,
            DATABASE_MAX_CONNECTIONS,
        )
    });
    let body = state.metrics.render(database_ready, pool_connections);
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
}

async fn current_user(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(pool) = state.database.as_ref() else {
        return contract::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "database is not configured",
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
        )
            .into_response(),
        Err(auth::AuthError::Configuration) => contract::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "OIDC authentication is not configured",
        ),
        Err(auth::AuthError::InvalidToken) => {
            contract::error_response(StatusCode::UNAUTHORIZED, "Invalid access token")
        }
        Err(auth::AuthError::Database) => contract::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "identity store unavailable",
        ),
    }
}

fn app(state: AppState) -> Router {
    let metrics_layer = state.metrics.clone();
    Router::new()
        .route("/", get(root))
        .route("/robots.txt", get(robots))
        .route("/app", get(app_redirect))
        .route("/app/", get(preview))
        .route("/app/styles.css", get(preview_styles))
        .route("/app/app.js", get(preview_script))
        .route("/app/config.json", get(auth_config))
        .route("/health/live", get(liveness))
        .route("/health/startup", get(startup))
        .route("/health/ready", get(readiness))
        .route("/metrics", get(metrics))
        .route("/api/v1/me", get(current_user))
        .nest(
            "/api/v1",
            Router::new()
                .merge(ai_agent::routes())
                .merge(budget::routes())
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
                .merge(credit::routes())
                .merge(ap_payment_controls::routes())
                .merge(collections::routes())
                .merge(org_inventory_setup::routes())
                .merge(pos::routes())
                .merge(pos_close::routes())
                .merge(fulfillment::routes())
                .merge(human_resources::routes())
                .merge(manufacturing_planning::routes())
                .merge(integrations_outbox_admin::routes())
                .merge(human_rs::routes())
                .merge(sales_crm::routes())
                .merge(manufacturing::routes()),
        )
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            metrics_layer,
            observability::request_layer,
        ))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    logging::init("arima-api");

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
        .max_connections(DATABASE_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy(&database_url)?;

    let ai_database_url = env::var("ARIMA_DB_AI_URL")
        .ok()
        .filter(|url| !url.trim().is_empty());
    let ai_database = match ai_database_url {
        Some(url) => Some(
            PgPoolOptions::new()
                .max_connections(DATABASE_MAX_CONNECTIONS)
                .acquire_timeout(Duration::from_secs(5))
                .connect_lazy(&url)?,
        ),
        None => None,
    };

    let state = AppState {
        database: Some(database),
        ai_database,
        ..AppState::default()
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

    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn browser_preview_assets_are_embedded_and_linked() {
        let html = include_str!("../../web/index.html");
        let css = include_str!("../../web/styles.css");
        let javascript = include_str!("../../web/app.js");

        assert!(html.contains("./styles.css"));
        assert!(html.contains("./app.js"));
        assert!(html.contains("id=\"api-state\""));
        assert!(html.contains("id=\"overview-view\""));
        assert!(html.contains("id=\"overview-connect-form\""));
        assert!(html.contains("id=\"overview-token\""));
        assert!(html.contains("id=\"overview-auth-state\""));
        assert!(html.contains("id=\"overview-disconnect\""));
        assert!(html.contains("id=\"overview-message\""));
        assert!(html.contains("id=\"overview-income\""));
        assert!(html.contains("id=\"overview-aging\""));
        assert!(html.contains("id=\"transactions\""));
        assert!(html.contains("id=\"overview-alerts\""));
        assert!(javascript.contains("refreshOverview"));
        assert!(javascript.contains("overview-connect-form"));
        assert!(html.contains("id=\"finance-advance-pay-bank\""));
        assert!(html.contains("id=\"finance-advance-pay-account\""));
        assert!(html.contains("id=\"finance-advance-pay-period\""));
        assert!(html.contains("id=\"finance-advance-apply-period\""));
        assert!(javascript.contains("setOptions(select, openPeriods"));
        assert!(html.contains("id=\"procurement-view\""));
        assert!(html.contains("id=\"procurement-connect-form\""));
        assert!(html.contains("id=\"people-view\""));
        assert!(html.contains("id=\"people-connect-form\""));
        assert!(html.contains("id=\"people-employee-form\""));
        assert!(html.contains("id=\"people-attendance-form\""));
        assert!(html.contains("id=\"people-department-form\""));
        assert!(html.contains("id=\"people-departments\""));
        assert!(javascript.contains("/people/employees"));
        assert!(javascript.contains("/people/attendance"));
        assert!(javascript.contains("/people/departments"));
        assert!(html.contains("id=\"manufacturing-view\""));
        assert!(html.contains("id=\"manufacturing-connect-form\""));
        assert!(html.contains("id=\"manufacturing-bom-form\""));
        assert!(html.contains("id=\"manufacturing-work-order-form\""));
        assert!(html.contains("id=\"manufacturing-production-run-form\""));
        assert!(html.contains("id=\"manufacturing-machine-status-form\""));
        assert!(html.contains("id=\"manufacturing-production-runs\""));
        assert!(html.contains("id=\"manufacturing-machine-status\""));
        assert!(javascript.contains("/manufacturing/boms"));
        assert!(javascript.contains("/manufacturing/work-orders"));
        assert!(javascript.contains("/manufacturing/production-runs"));
        assert!(javascript.contains("/manufacturing/machine-status"));
        assert!(html.contains("id=\"inventory-view\""));
        assert!(html.contains("id=\"inventory-connect-form\""));
        assert!(html.contains("id=\"inventory-item-form\""));
        assert!(html.contains("id=\"inventory-warehouse-form\""));
        assert!(html.contains("id=\"inventory-adjustment-form\""));
        assert!(html.contains("id=\"inventory-transfer-form\""));
        assert!(html.contains("id=\"customers-view\""));
        assert!(html.contains("id=\"customers-create-form\""));
        assert!(html.contains("id=\"crm-lead-form\""));
        assert!(html.contains("id=\"crm-contact-form\""));
        assert!(html.contains("id=\"crm-opportunity-form\""));
        assert!(html.contains("id=\"crm-campaign-form\""));
        assert!(javascript.contains("/crm/leads"));
        assert!(javascript.contains("/crm/contacts"));
        assert!(javascript.contains("/crm/opportunities"));
        assert!(javascript.contains("/crm/campaigns"));
        assert!(html.contains("id=\"reports-view\""));
        assert!(html.contains("id=\"reports-filter-form\""));
        assert!(html.contains("id=\"settings-view\""));
        assert!(html.contains("id=\"settings-connect-form\""));
        assert!(html.contains("id=\"settings-branch-form\""));
        assert!(html.contains("id=\"settings-uom-form\""));
        assert!(html.contains("id=\"settings-branch-assign-form\""));
        assert!(html.contains("id=\"settings-conversion-form\""));
        assert!(javascript.contains("/organization/branches"));
        assert!(javascript.contains("/inventory/uom"));
        assert!(javascript.contains("/inventory/uom/conversions"));
        assert!(javascript.contains("/crm/customers"));
        assert!(javascript.contains("/accounting/reports/trial-balance"));
        assert!(javascript.contains("/accounting/reports/income-statement"));
        assert!(javascript.contains("/accounting/reports/balance-sheet"));
        assert!(javascript.contains("/finance/reports/receivables-aging"));
        assert!(javascript.contains("/finance/reports/payables-aging"));
        assert!(javascript.contains("/finance/reports/posting-integrity"));
        assert!(javascript.contains("/inventory/stock/adjustments"));
        assert!(javascript.contains("/inventory/stock/transfers"));
        assert!(javascript.contains("/inventory/stock/balances"));
        assert!(javascript.contains("/inventory/stock/movements"));
        assert!(html.contains("id=\"pos-view\""));
        assert!(html.contains("id=\"pos-connect-form\""));
        assert!(html.contains("id=\"pos-register-form\""));
        assert!(html.contains("id=\"pos-open-session-form\""));
        assert!(html.contains("id=\"pos-cash-movement-form\""));
        assert!(html.contains("id=\"pos-close-session-form\""));
        assert!(html.contains("id=\"pos-sale-form\""));
        assert!(javascript.contains("/pos/registers"));
        assert!(javascript.contains("/pos/sessions"));
        assert!(javascript.contains("/pos/sales"));
        assert!(javascript.contains("/tenders"));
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
        assert!(html.contains("id=\"treasury-view\""));
        assert!(html.contains("id=\"treasury-connect-form\""));
        assert!(html.contains("id=\"treasury-account-form\""));
        assert!(html.contains("id=\"treasury-map-form\""));
        assert!(html.contains("id=\"treasury-statement-form\""));
        assert!(html.contains("id=\"treasury-reconciliation-form\""));
        assert!(html.contains("id=\"treasury-add-match\""));
        assert!(javascript.contains("/treasury/bank-statements/lines"));
        assert!(javascript.contains("/treasury/bank-reconciliations"));
        assert!(javascript.contains("ledger-account"));
        assert!(html.contains("id=\"integrations-view\""));
        assert!(html.contains("id=\"integrations-connect-form\""));
        assert!(html.contains("id=\"integrations-outbox\""));
        assert!(javascript.contains("/integrations/outbox"));
        assert!(javascript.contains("integrations.outbox.read"));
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
        assert!(html.contains("data-oidc-login"));
        assert!(javascript.contains("/app/config.json"));
        assert!(javascript.contains("code_challenge_method"));
        assert!(javascript.contains("code_verifier"));
        assert!(!javascript.contains("localStorage"));
        assert!(!javascript.contains("sessionStorage"));
        assert!(!javascript.contains("document.cookie"));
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
    async fn liveness_and_startup_are_independent_of_database_availability() {
        let live = liveness().await;
        assert_eq!(live.0.status, "alive");
        assert_eq!(live.0.version, APP_VERSION);
        assert!(!live.0.revision.is_empty());
        let started = startup().await;
        assert_eq!(started.0.status, "started");
        assert_eq!(started.0.version, APP_VERSION);
    }

    #[tokio::test]
    async fn readiness_fails_closed_without_a_database() {
        let response = readiness(State(AppState::default())).await.into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("readiness error body must be readable");
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "not_ready");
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
            ..AppState::default()
        }))
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("readiness body must be readable");
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "ready");
        assert_eq!(json["version"], APP_VERSION);
    }

    #[tokio::test]
    async fn root_preserves_the_existing_api_identity_contract() {
        let response = root().await;
        assert_eq!(response.0.name, "ARIMA Operations Platform API");
        assert_eq!(response.0.version, APP_VERSION);
        assert_eq!(response.0.status, "foundation");
        assert!(!response.0.revision.is_empty());
    }

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn error_responses_include_stable_envelope_and_correlated_request_id() {
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/me")
                    .header("x-request-id", "client-request-123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers().get("x-request-id").unwrap(),
            "client-request-123"
        );
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["type"], "about:blank");
        assert_eq!(json["status"], 503);
        assert_eq!(json["code"], "SERVICE_UNAVAILABLE");
        assert_eq!(json["detail"], "database is not configured");
        assert_eq!(json["trace_id"], "client-request-123");
    }

    #[tokio::test]
    async fn generated_request_ids_are_propagated_to_success_headers() {
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/health/live")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::OK);
        let generated = response
            .headers()
            .get("x-request-id")
            .and_then(|value| value.to_str().ok())
            .expect("request id must be generated");
        assert!(!generated.is_empty());
        assert!(generated.len() <= 128);
    }

    #[tokio::test]
    async fn metrics_exposes_bounded_service_health_without_outbox_role_bypass() {
        let state = AppState::default();
        let response = app(state)
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("text/plain")
        );
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("arima_build_info{version="));
        assert!(body.contains("arima_database_ready 0"));
        assert!(body.contains("arima_http_requests_total"));
        assert!(!body.contains("arima_outbox"));
    }

    #[tokio::test]
    async fn robots_txt_disallows_all_crawlers() {
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/robots.txt")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8(body.to_vec()).unwrap(),
            "User-Agent: *\nDisallow: /\n"
        );
    }

    #[tokio::test]
    async fn app_without_trailing_slash_redirects_preserving_query() {
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/app?view=pos")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(
            response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok()),
            Some("/app/?view=pos")
        );
    }

    #[tokio::test]
    async fn public_service_endpoints_carry_noindex_header() {
        for uri in ["/", "/health/live", "/metrics"] {
            let response = app(AppState::default())
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .expect("router must respond");
            assert_eq!(
                response
                    .headers()
                    .get("x-robots-tag")
                    .and_then(|value| value.to_str().ok()),
                Some("noindex, nofollow"),
                "missing noindex header for {uri}"
            );
        }
    }

    #[tokio::test]
    async fn auth_config_exposes_only_public_oidc_fields() {
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/app/config.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(content_type.contains("application/json"));
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(json["issuer"].is_string() || json["issuer"].is_null());
        assert!(json["client_id"].is_string() || json["client_id"].is_null());
        assert!(json.get("client_secret").is_none());
    }

    // --- tracing correlation test helpers ---

    /// Collects `tracing` events emitted while the router handles requests,
    /// so tests can assert structured request logs carry the correlated
    /// `request_id` and no secret/PII fields.
    #[derive(Clone, Default)]
    struct LogCapture {
        events: Arc<Mutex<Vec<LogEvent>>>,
    }

    #[allow(dead_code)]
    #[derive(Clone, Debug, Default)]
    struct LogEvent {
        target: String,
        level: Option<String>,
        fields: BTreeMap<String, String>,
    }

    impl LogCapture {
        fn events(&self) -> Vec<LogEvent> {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }
    }

    #[derive(Default)]
    struct FieldVisitor(BTreeMap<String, String>);

    impl tracing::field::Visit for FieldVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.insert(field.name().to_owned(), value.to_owned());
        }
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0
                .entry(field.name().to_owned())
                .or_insert_with(|| format!("{value:?}"));
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            self.0.insert(field.name().to_owned(), value.to_string());
        }
        fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
            self.0.insert(field.name().to_owned(), value.to_string());
        }
        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            self.0.insert(field.name().to_owned(), value.to_string());
        }
        fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
            self.0.insert(field.name().to_owned(), value.to_string());
        }
    }

    impl FieldVisitor {
        fn fields(self) -> BTreeMap<String, String> {
            self.0
        }
    }

    impl<S> tracing_subscriber::layer::Layer<S> for LogCapture
    where
        S: tracing::Subscriber,
    {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut visitor = FieldVisitor::default();
            event.record(&mut visitor);
            let mut events = self
                .events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            events.push(LogEvent {
                target: event.metadata().target().to_owned(),
                level: Some(event.metadata().level().to_string()),
                fields: visitor.fields(),
            });
        }
    }

    /// AC6: `request_id` appears in the structured log record (not only the
    /// response body), and the log payload is free of secrets/PII (AC7).
    #[tokio::test]
    async fn request_id_appears_in_structured_log_records() {
        let capture = LogCapture::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        let _guard = tracing::subscriber::set_default(subscriber);

        let client_request_id = "client-req-log-1";
        let response = app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/me")
                    .header("x-request-id", client_request_id)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("router must respond");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers().get("x-request-id").unwrap(),
            client_request_id
        );

        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("error body must be readable");
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["trace_id"], client_request_id);

        let events = capture.events();
        let http_events: Vec<&LogEvent> = events
            .iter()
            .filter(|event| {
                ["request_id", "method", "endpoint", "status"]
                    .iter()
                    .all(|field| event.fields.contains_key(*field))
            })
            .collect();
        assert!(
            !http_events.is_empty(),
            "expected an http.request.completed log record carrying request_id, method, endpoint and status"
        );

        let record = http_events[0];
        let strip_quotes = |value: &str| -> String { value.trim_matches('"').to_owned() };
        assert_eq!(
            strip_quotes(
                record
                    .fields
                    .get("request_id")
                    .expect("request_id must be logged")
            ),
            client_request_id,
            "logged request_id must match the response trace_id"
        );
        assert_eq!(
            record.fields.get("method").map(|value| value.as_str()),
            Some("GET")
        );
        assert_eq!(
            record.fields.get("endpoint").map(|value| value.as_str()),
            Some("/api/v1/me")
        );
        assert_eq!(
            record.fields.get("status").map(|value| value.as_str()),
            Some("503")
        );
        assert!(
            record
                .fields
                .get("duration_ms")
                .is_some_and(|value| value.parse::<f64>().is_ok()),
            "duration_ms must be logged as a number"
        );

        // AC7 / PII-safe: only the documented request-log fields are present,
        // and none carry authorization tokens, credentials or personal data.
        let allowed_fields = [
            "request_id",
            "method",
            "endpoint",
            "status",
            "duration_ms",
            "message",
        ];
        for (field, value) in &record.fields {
            assert!(
                allowed_fields.contains(&field.as_str()),
                "unexpected log field {field} = {value}"
            );
            let lowered = value.to_ascii_lowercase();
            assert!(
                !lowered.contains("authorization")
                    && !lowered.contains("bearer")
                    && !lowered.contains("token")
                    && !lowered.contains("secret")
                    && !lowered.contains("password")
                    && !lowered.contains("tenant_id")
                    && !lowered.contains("user_id"),
                "secret or PII-like value in log field {field}"
            );
        }
    }
}

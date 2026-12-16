//! Fulfillment: shipment posting and sales/purchase return posting.

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{AppState, domain};

mod returns;
mod shipment;

#[derive(Debug, Deserialize, Serialize)]
struct ShipmentLine {
    sales_order_line_id: Uuid,
    quantity: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct ShipmentInput {
    sales_order_id: Uuid,
    warehouse_id: Uuid,
    shipment_number: String,
    lines: Vec<ShipmentLine>,
}
#[derive(Debug, Deserialize, Serialize)]
struct ReturnLine {
    source_line_id: Uuid,
    quantity: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct ReturnInput {
    source_id: Uuid,
    return_number: String,
    reason: String,
    lines: Vec<ReturnLine>,
}
fn error(s: StatusCode, d: &'static str) -> Response {
    (s, Json(json!({"detail":d}))).into_response()
}
fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}
fn qty(v: &str) -> bool {
    if v.is_empty() || v.starts_with('-') || v.starts_with('+') {
        return false;
    }
    let mut p = v.split('.');
    let w = p.next().unwrap_or_default();
    let f = p.next();
    p.next().is_none()
        && !w.is_empty()
        && w.len() <= 16
        && w.bytes().all(|b| b.is_ascii_digit())
        && f.is_none_or(|x| !x.is_empty() && x.len() <= 4 && x.bytes().all(|b| b.is_ascii_digit()))
        && (w.bytes().any(|b| b != b'0') || f.is_some_and(|x| x.bytes().any(|b| b != b'0')))
}
async fn begin(
    pool: &PgPool,
    t: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, t)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/fulfillment/shipments",
            get(shipment::list_shipments).post(shipment::create_shipment),
        )
        .route(
            "/fulfillment/shipments/{id}/post",
            axum::routing::post(shipment::post_shipment),
        )
        .route(
            "/sales/returns",
            get(returns::list_sales_returns).post(returns::create_sales_return),
        )
        .route(
            "/sales/returns/{id}/post",
            axum::routing::post(returns::post_sales_return),
        )
        .route(
            "/procurement/returns",
            get(returns::list_purchase_returns).post(returns::create_purchase_return),
        )
        .route(
            "/procurement/returns/{id}/post",
            axum::routing::post(returns::post_purchase_return),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fulfillment_quantities_require_positive_fixed_precision_decimals() {
        assert!(qty("1.2500"));
        assert!(!qty("0"));
        assert!(!qty("-1"));
        assert!(!qty("1.00000"));
        assert!(!qty("1e4"));
    }
}

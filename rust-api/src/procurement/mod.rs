use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{AppState, domain};

mod goods_receipts;
mod purchase_orders;
mod suppliers;

#[derive(Debug, Deserialize, Serialize)]
struct SupplierInput {
    code: String,
    name: String,
    email: Option<String>,
    tax_identifier: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct PurchaseOrderLineInput {
    item_id: Uuid,
    description: Option<String>,
    quantity: String,
    unit_price: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct PurchaseOrderInput {
    supplier_id: Uuid,
    order_number: String,
    currency: Option<String>,
    lines: Vec<PurchaseOrderLineInput>,
}

#[derive(Debug, Deserialize, Serialize)]
struct GoodsReceiptLineInput {
    purchase_order_line_id: Uuid,
    warehouse_id: Uuid,
    quantity: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct GoodsReceiptInput {
    purchase_order_id: Uuid,
    receipt_number: String,
    lines: Vec<GoodsReceiptLineInput>,
}

fn error(status: StatusCode, detail: &'static str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"detail": detail})))
}

fn valid_idempotency_key(value: &str) -> bool {
    (8..=200).contains(&value.trim().len())
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_idempotency_key(value))
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn begin_tenant(
    pool: &PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}

async fn authorized(
    headers: &HeaderMap,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    permission: &str,
) -> Result<crate::auth::Principal, StatusCode> {
    domain::authorize_in_transaction(headers, tx, permission).await
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/procurement/suppliers",
            get(suppliers::list_suppliers).post(suppliers::create_supplier),
        )
        .route(
            "/procurement/purchase-orders",
            get(purchase_orders::list_purchase_orders).post(purchase_orders::create_purchase_order),
        )
        .route(
            "/procurement/purchase-orders/{id}",
            get(purchase_orders::get_purchase_order),
        )
        .route(
            "/procurement/purchase-orders/{id}/approve",
            post(purchase_orders::approve_purchase_order),
        )
        .route(
            "/procurement/goods-receipts",
            get(goods_receipts::list_goods_receipts).post(goods_receipts::post_goods_receipt),
        )
}

#[cfg(test)]
mod tests {
    use super::valid_idempotency_key;

    #[test]
    fn idempotency_keys_must_be_between_8_and_200_characters() {
        assert!(!valid_idempotency_key(""));
        assert!(!valid_idempotency_key("short"));
        assert!(valid_idempotency_key("valid-key"));
        assert!(valid_idempotency_key(&"x".repeat(200)));
        assert!(!valid_idempotency_key(&"x".repeat(201)));
        assert!(!valid_idempotency_key("        "));
    }
}

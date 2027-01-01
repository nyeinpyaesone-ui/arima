use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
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
    uom_id: Option<Uuid>,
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
    uom_id: Option<Uuid>,
    lot_number: Option<String>,
    serial_number: Option<String>,
    expiry_date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, Serialize)]
struct GoodsReceiptInput {
    purchase_order_id: Uuid,
    receipt_number: String,
    lines: Vec<GoodsReceiptLineInput>,
}

fn error(status: StatusCode, detail: &'static str) -> Response {
    crate::contract::error_response(status, detail)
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
            "/procurement/purchase-orders/{id}/cancel",
            post(purchase_orders::cancel_purchase_order),
        )
        .route(
            "/procurement/goods-receipts",
            get(goods_receipts::list_goods_receipts).post(goods_receipts::post_goods_receipt),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::Row;

    #[test]
    fn idempotency_keys_must_be_between_8_and_200_characters() {
        assert!(!valid_idempotency_key(""));
        assert!(!valid_idempotency_key("short"));
        assert!(valid_idempotency_key("valid-key"));
        assert!(valid_idempotency_key(&"x".repeat(200)));
        assert!(!valid_idempotency_key(&"x".repeat(201)));
        assert!(!valid_idempotency_key("        "));
    }

    #[tokio::test]
    async fn goods_receipts_and_purchase_returns_enforce_caps_idempotency_and_tenant_isolation() {
        use crate::test_support::{connect_pools, seed_identity, seed_stock_receipt, send_json};
        use axum::http::Method;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-routes",
            &[
                "procurement.suppliers.read",
                "procurement.suppliers.create",
                "procurement.purchase_orders.read",
                "procurement.purchase_orders.create",
                "procurement.purchase_orders.approve",
                "procurement.goods_receipts.read",
                "procurement.goods_receipts.post",
                "procurement.returns.read",
                "procurement.returns.create",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Procurement warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(warehouse.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Component','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-P-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");

        let tenant_b = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        let warehouse_b = Uuid::new_v4();
        let item_b = Uuid::new_v4();
        let supplier_b = Uuid::new_v4();
        let order_b = Uuid::new_v4();
        let order_line_b = Uuid::new_v4();
        let receipt_b = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Procurement tenant B',$2)")
            .bind(tenant_b)
            .bind(format!("procurement-b-{tenant_b}"))
            .execute(&admin)
            .await
            .expect("seed isolated tenant B");
        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','Tenant B user')",
        )
        .bind(user_b)
        .bind(tenant_b)
        .bind(format!("{user_b}@example.test"))
        .execute(&admin)
        .await
        .expect("seed tenant B user");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B warehouse')",
        )
        .bind(warehouse_b)
        .bind(tenant_b)
        .bind(warehouse_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Component','EA')",
        )
        .bind(item_b)
        .bind(tenant_b)
        .bind(format!("SKU-B-{item_b}"))
        .execute(&admin)
        .await
        .expect("seed tenant B item");
        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B supplier')",
        )
        .bind(supplier_b)
        .bind(tenant_b)
        .bind(supplier_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B supplier");
        sqlx::query(
            "INSERT INTO purchase_orders(id,tenant_id,supplier_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','APPROVED',$5)",
        )
        .bind(order_b)
        .bind(tenant_b)
        .bind(supplier_b)
        .bind(format!("PO-B-{order_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B purchase order");
        sqlx::query(
            "INSERT INTO purchase_order_lines
             (id,tenant_id,purchase_order_id,line_number,item_id,quantity_ordered,quantity_received,unit_price)
             VALUES($1,$2,$3,1,$4,5,5,3.25)",
        )
        .bind(order_line_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(item_b)
        .execute(&admin)
        .await
        .expect("seed tenant B purchase order line");
        seed_stock_receipt(&admin, tenant_b, warehouse_b, item_b, user_b, "5").await;
        let movement_b: Uuid = sqlx::query_scalar(
            "SELECT id FROM stock_movements
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant_b)
        .bind(warehouse_b)
        .bind(item_b)
        .fetch_one(&admin)
        .await
        .expect("read tenant B stock movement");
        sqlx::query(
            "INSERT INTO goods_receipts(id,tenant_id,purchase_order_id,receipt_number,status,received_by)
             VALUES($1,$2,$3,$4,'POSTED',$5)",
        )
        .bind(receipt_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(format!("GR-B-{receipt_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B goods receipt");
        sqlx::query(
            "INSERT INTO goods_receipt_lines
             (id,tenant_id,goods_receipt_id,purchase_order_line_id,warehouse_id,item_id,quantity,stock_movement_id)
             VALUES($1,$2,$3,$4,$5,$6,5,$7)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_b)
        .bind(receipt_b)
        .bind(order_line_b)
        .bind(warehouse_b)
        .bind(item_b)
        .bind(movement_b)
        .execute(&admin)
        .await
        .expect("seed tenant B goods receipt line");

        let app = Router::new()
            .merge(routes())
            .merge(crate::fulfillment::routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        let (supplier_status, supplier) = send_json(
            &app,
            Method::POST,
            "/procurement/suppliers",
            &token,
            Some("proc-supplier-create-001"),
            Some(json!({
                "code": format!("SUP-A-{}", tenant.simple()),
                "name": "Supplier A",
                "email": null,
                "tax_identifier": null
            })),
        )
        .await;
        assert_eq!(supplier_status, StatusCode::CREATED);
        let supplier_id = supplier["id"].as_str().expect("supplier id").to_owned();

        let order_payload = json!({
            "supplier_id": supplier_id,
            "order_number": format!("PO-A-{tenant}"),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Component",
                "quantity": "10",
                "unit_price": "4.50"
            }]
        });
        let (order_status, created_order) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("proc-po-create-001"),
            Some(order_payload),
        )
        .await;
        assert_eq!(order_status, StatusCode::CREATED);
        let order_id = created_order["id"].as_str().expect("order id").to_owned();
        let order_line = created_order["line_ids"][0]
            .as_str()
            .expect("order line id")
            .to_owned();
        let (approve_status, approved) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{order_id}/approve"),
            &token,
            Some("proc-po-approve-001"),
            None,
        )
        .await;
        assert_eq!(approve_status, StatusCode::OK);
        assert_eq!(approved["status"], "APPROVED");

        let receipt_payload = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-A-1-{tenant}"),
            "lines": [{
                "purchase_order_line_id": order_line,
                "warehouse_id": warehouse,
                "quantity": "8"
            }]
        });
        let (receipt_status, receipt) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-create-001"),
            Some(receipt_payload.clone()),
        )
        .await;
        assert_eq!(receipt_status, StatusCode::CREATED);
        assert_eq!(receipt["purchase_order_status"], "PARTIALLY_RECEIVED");
        let receipt_id = receipt["id"].as_str().expect("receipt id").to_owned();
        let (receipt_replay_status, receipt_replayed) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-create-001"),
            Some(receipt_payload),
        )
        .await;
        assert_eq!(receipt_replay_status, StatusCode::CREATED);
        assert_eq!(receipt_replayed["id"], receipt["id"]);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM goods_receipts
             WHERE tenant_id=$1 AND receipt_number=$2",
        )
        .bind(tenant)
        .bind(format!("GR-A-1-{tenant}"))
        .fetch_one(&admin)
        .await
        .expect("count created goods receipts");
        let receipt_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='goods_receipt.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&receipt_id)
        .fetch_one(&admin)
        .await
        .expect("count goods receipt posting audits");
        assert_eq!(receipt_count, 1);
        assert_eq!(receipt_audits, 1);
        let balance: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after receipt");
        assert_eq!(balance, "8.0000");

        let (duplicate_receipt_status, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-duplicate-001"),
            Some(json!({
                "purchase_order_id": order_id,
                "receipt_number": format!("GR-A-1-{tenant}"),
                "lines": [{
                    "purchase_order_line_id": order_line,
                    "warehouse_id": warehouse,
                    "quantity": "1"
                }]
            })),
        )
        .await;
        assert_eq!(
            duplicate_receipt_status,
            StatusCode::CONFLICT,
            "a new key must not bypass the unique receipt number"
        );
        let (over_receipt_status, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-over-001"),
            Some(json!({
                "purchase_order_id": order_id,
                "receipt_number": format!("GR-A-OVER-{tenant}"),
                "lines": [{
                    "purchase_order_line_id": order_line,
                    "warehouse_id": warehouse,
                    "quantity": "3"
                }]
            })),
        )
        .await;
        assert_eq!(
            over_receipt_status,
            StatusCode::CONFLICT,
            "receipt quantity must not exceed remaining ordered quantity"
        );
        let balance_after_rejected: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected receipt");
        assert_eq!(balance_after_rejected, "8.0000");

        let (exact_status, exact_receipt) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-create-exact-001"),
            Some(json!({
                "purchase_order_id": order_id,
                "receipt_number": format!("GR-A-2-{tenant}"),
                "lines": [{
                    "purchase_order_line_id": order_line,
                    "warehouse_id": warehouse,
                    "quantity": "2"
                }]
            })),
        )
        .await;
        assert_eq!(exact_status, StatusCode::CREATED);
        assert_eq!(exact_receipt["purchase_order_status"], "RECEIVED");
        let order_received: String = sqlx::query_scalar(
            "SELECT status FROM purchase_orders WHERE tenant_id=$1 AND id=$2::uuid",
        )
        .bind(tenant)
        .bind(&order_id)
        .fetch_one(&admin)
        .await
        .expect("read purchase order state");
        assert_eq!(order_received, "RECEIVED");

        let receipt_line: Uuid = sqlx::query_scalar(
            "SELECT id FROM goods_receipt_lines
             WHERE tenant_id=$1 AND goods_receipt_id=$2::uuid",
        )
        .bind(tenant)
        .bind(&receipt_id)
        .fetch_one(&admin)
        .await
        .expect("read goods receipt line id");
        let return_payload = json!({
            "source_id": receipt_id,
            "return_number": format!("PR-A-1-{tenant}"),
            "reason": "damaged on arrival",
            "lines": [{"source_line_id": receipt_line, "quantity": "4"}]
        });
        let (return_status, created_return) = send_json(
            &app,
            Method::POST,
            "/procurement/returns",
            &token,
            Some("proc-pr-create-001"),
            Some(return_payload.clone()),
        )
        .await;
        assert_eq!(return_status, StatusCode::CREATED);
        let return_id = created_return["id"]
            .as_str()
            .expect("purchase return id")
            .to_owned();
        let (return_replay_status, return_replayed) = send_json(
            &app,
            Method::POST,
            "/procurement/returns",
            &token,
            Some("proc-pr-create-001"),
            Some(return_payload),
        )
        .await;
        assert_eq!(return_replay_status, StatusCode::CREATED);
        assert_eq!(return_replayed["id"], created_return["id"]);
        let return_created_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='purchase_return.created' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count purchase return creation audits");
        assert_eq!(return_created_audits, 1);

        let return_post_uri = format!("/procurement/returns/{return_id}/post");
        let (return_post_status, return_posted) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("proc-pr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_post_status, StatusCode::OK);
        assert_eq!(return_posted["status"], "POSTED");
        let (return_replay_post_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("proc-pr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_replay_post_status, StatusCode::OK);
        let (return_repost_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("proc-pr-post-new-key-001"),
            None,
        )
        .await;
        assert_eq!(return_repost_status, StatusCode::CONFLICT);
        let return_post_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='purchase_return.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count purchase return posting audits");
        assert_eq!(return_post_audits, 1);
        let reconciliation: (String, String) = sqlx::query_as(
            "SELECT b.quantity_on_hand::text,
                    COALESCE((SELECT SUM(CASE WHEN m.direction='IN' THEN m.quantity ELSE -m.quantity END)
                              FROM stock_movements m
                              WHERE m.tenant_id=b.tenant_id
                                AND m.warehouse_id=b.warehouse_id
                                AND m.item_id=b.item_id),0)::text
             FROM stock_balances b
             WHERE b.tenant_id=$1 AND b.warehouse_id=$2 AND b.item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("reconcile stock balance with movement ledger");
        assert_eq!(reconciliation, ("6.0000".to_owned(), "6.0000".to_owned()));

        let (over_return_status, over_return) = send_json(
            &app,
            Method::POST,
            "/procurement/returns",
            &token,
            Some("proc-pr-create-over-001"),
            Some(json!({
                "source_id": receipt_id,
                "return_number": format!("PR-A-OVER-{tenant}"),
                "reason": "second return exceeds original quantity",
                "lines": [{"source_line_id": receipt_line, "quantity": "5"}]
            })),
        )
        .await;
        assert_eq!(over_return_status, StatusCode::CREATED);
        let over_return_id = over_return["id"]
            .as_str()
            .expect("over return id")
            .to_owned();
        let (over_return_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/returns/{over_return_id}/post"),
            &token,
            Some("proc-pr-post-over-001"),
            None,
        )
        .await;
        assert_eq!(
            over_return_post_status,
            StatusCode::CONFLICT,
            "return quantity must not exceed unreturned receipt quantity"
        );
        let over_return_state: String = sqlx::query_scalar(
            "SELECT status FROM purchase_returns WHERE tenant_id=$1 AND id=$2::uuid",
        )
        .bind(tenant)
        .bind(&over_return_id)
        .fetch_one(&admin)
        .await
        .expect("read rejected purchase return state");
        assert_eq!(over_return_state, "DRAFT");
        let final_balance: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected purchase return");
        assert_eq!(final_balance, "6.0000");

        let (suppliers_list_status, suppliers_list) = send_json(
            &app,
            Method::GET,
            "/procurement/suppliers",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(suppliers_list_status, StatusCode::OK);
        assert_eq!(suppliers_list.as_array().expect("supplier list").len(), 1);
        assert!(
            suppliers_list
                .as_array()
                .expect("supplier list")
                .iter()
                .all(|entry| entry["id"] != json!(supplier_b.to_string()))
        );
        let (orders_list_status, orders_list) = send_json(
            &app,
            Method::GET,
            "/procurement/purchase-orders",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(orders_list_status, StatusCode::OK);
        assert_eq!(orders_list.as_array().expect("order list").len(), 1);
        assert!(
            orders_list
                .as_array()
                .expect("order list")
                .iter()
                .all(|entry| entry["id"] != json!(order_b.to_string()))
        );
        let (receipts_list_status, receipts_list) = send_json(
            &app,
            Method::GET,
            "/procurement/goods-receipts",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(receipts_list_status, StatusCode::OK);
        assert_eq!(receipts_list.as_array().expect("receipt list").len(), 2);
        assert!(
            receipts_list
                .as_array()
                .expect("receipt list")
                .iter()
                .all(|entry| entry["id"] != json!(receipt_b.to_string()))
        );
        let (foreign_order_status, _) = send_json(
            &app,
            Method::GET,
            &format!("/procurement/purchase-orders/{order_b}"),
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(foreign_order_status, StatusCode::NOT_FOUND);
        let (foreign_create_order_status, _) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("proc-po-create-foreign-001"),
            Some(json!({
                "supplier_id": supplier_b,
                "order_number": format!("PO-FOREIGN-{tenant}"),
                "currency": "MMK",
                "lines": [{
                    "item_id": item,
                    "description": "Component",
                    "quantity": "1",
                    "unit_price": "1"
                }]
            })),
        )
        .await;
        assert_eq!(foreign_create_order_status, StatusCode::CONFLICT);
        let (foreign_receipt_status, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-create-foreign-001"),
            Some(json!({
                "purchase_order_id": order_b,
                "receipt_number": format!("GR-FOREIGN-{tenant}"),
                "lines": [{
                    "purchase_order_line_id": order_line_b,
                    "warehouse_id": warehouse,
                    "quantity": "1"
                }]
            })),
        )
        .await;
        assert_eq!(foreign_receipt_status, StatusCode::NOT_FOUND);
        let (foreign_return_status, _) = send_json(
            &app,
            Method::POST,
            "/procurement/returns",
            &token,
            Some("proc-pr-create-foreign-001"),
            Some(json!({
                "source_id": receipt_b,
                "return_number": format!("PR-FOREIGN-{tenant}"),
                "reason": "foreign source",
                "lines": [{"source_line_id": Uuid::new_v4(), "quantity": "1"}]
            })),
        )
        .await;
        assert_eq!(foreign_return_status, StatusCode::CONFLICT);
        let tenant_b_balance: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant_b)
        .bind(warehouse_b)
        .bind(item_b)
        .fetch_one(&admin)
        .await
        .expect("read tenant B stock balance");
        assert_eq!(
            tenant_b_balance, "5.0000",
            "cross-tenant rejection must not mutate tenant B stock"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn purchase_order_rejects_invalid_uom() {
        use crate::test_support::{connect_pools, seed_identity, send_json};
        use axum::http::Method;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-uom-test",
            &[
                "procurement.suppliers.read",
                "procurement.suppliers.create",
                "procurement.purchase_orders.read",
                "procurement.purchase_orders.create",
                "procurement.purchase_orders.approve",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        // Create warehouse
        let warehouse = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Test warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(warehouse.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed warehouse");

        // Seed UOMs for this test tenant (EA, KG, M, L)
        let ea_uom = Uuid::new_v4();
        let kg_uom = Uuid::new_v4();
        let m_uom = Uuid::new_v4();
        let l_uom = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO units_of_measure(id,tenant_id,code,name,dimension,is_active) VALUES
            ($1,$2,'EA','Each','COUNT',true),
            ($3,$2,'KG','Kilogram','MASS',true),
            ($4,$2,'M','Meter','LENGTH',true),
            ($5,$2,'L','Liter','VOLUME',true)",
        )
        .bind(ea_uom)
        .bind(tenant)
        .bind(kg_uom)
        .bind(m_uom)
        .bind(l_uom)
        .execute(&admin)
        .await
        .expect("seed UOMs for test tenant");

        // Create item with base_uom = EA
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Component','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-UOM-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");

        // Create conversion from KG to EA (1 KG = 10 EA)
        sqlx::query(
            "INSERT INTO item_uom_conversions(id,tenant_id,item_id,from_uom_id,to_uom_id,factor) VALUES($1,$2,$3,$4,$5,10.0)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(item)
        .bind(kg_uom)
        .bind(ea_uom)
        .execute(&admin)
        .await
        .expect("seed conversion");

        // Create supplier
        let supplier = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,$3,'Test Supplier')",
        )
        .bind(supplier)
        .bind(tenant)
        .bind(supplier.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed supplier");

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        // Test 1: PO without UOM should default to item's base_uom (EA)
        let order_payload = json!({
            "supplier_id": supplier,
            "order_number": format!("PO-NO-UOM-{tenant}"),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Component",
                "quantity": "10",
                "unit_price": "4.50"
            }]
        });
        let (status, response) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("po-uom-test-1"),
            Some(order_payload),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "PO without UOM should succeed");
        let order_id = response["id"].as_str().expect("order id").to_owned();

        // Verify the line has uom_id = EA
        let line_uom: Uuid = sqlx::query_scalar(
            "SELECT uom_id FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2::uuid",
        )
        .bind(tenant)
        .bind(&order_id)
        .fetch_one(&admin)
        .await
        .expect("get line uom");
        assert_eq!(
            line_uom, ea_uom,
            "PO without UOM should default to base_uom"
        );

        // Test 2: PO with valid conversion UOM (KG) should succeed
        let order_payload2 = json!({
            "supplier_id": supplier,
            "order_number": format!("PO-WITH-KG-{tenant}"),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Component",
                "quantity": "5",
                "unit_price": "45.00",
                "uom_id": kg_uom.to_string()
            }]
        });
        let (status2, response2) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("po-uom-test-2"),
            Some(order_payload2),
        )
        .await;
        assert_eq!(
            status2,
            StatusCode::CREATED,
            "PO with valid conversion UOM should succeed"
        );
        let order_id2 = response2["id"].as_str().expect("order id").to_owned();

        // Verify the line has uom_id = KG
        let line_uom2: Uuid = sqlx::query_scalar(
            "SELECT uom_id FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2::uuid",
        )
        .bind(tenant)
        .bind(&order_id2)
        .fetch_one(&admin)
        .await
        .expect("get line uom 2");
        assert_eq!(line_uom2, kg_uom, "PO with KG UOM should store KG");

        // Test 3: PO with invalid UOM (no conversion, not base_uom) should fail
        let invalid_uom = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO units_of_measure(id,tenant_id,code,name,dimension,is_active) VALUES($1,$2,'PCS','Pieces','COUNT',true)",
        )
        .bind(invalid_uom)
        .bind(tenant)
        .execute(&admin)
        .await
        .expect("seed invalid UOM");

        let order_payload3 = json!({
            "supplier_id": supplier,
            "order_number": format!("PO-INV-UOM-{}", tenant.simple()),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Component",
                "quantity": "10",
                "unit_price": "4.50",
                "uom_id": invalid_uom.to_string()
            }]
        });
        let (status3, _) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("po-uom-test-3"),
            Some(order_payload3),
        )
        .await;
        assert_eq!(
            status3,
            StatusCode::CONFLICT,
            "PO with invalid UOM should fail"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn goods_receipt_validates_uom_and_tracks_lot_serial() {
        use crate::test_support::{connect_pools, seed_identity, send_json};
        use axum::http::Method;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-gr-uom-test",
            &[
                "procurement.suppliers.read",
                "procurement.suppliers.create",
                "procurement.purchase_orders.read",
                "procurement.purchase_orders.create",
                "procurement.purchase_orders.approve",
                "procurement.goods_receipts.read",
                "procurement.goods_receipts.post",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        // Create warehouse
        let warehouse = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Test warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(warehouse.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed warehouse");

        // Seed UOMs for this test tenant (EA, KG)
        let ea_uom = Uuid::new_v4();
        let kg_uom = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO units_of_measure(id,tenant_id,code,name,dimension,is_active) VALUES
            ($1,$2,'EA','Each','COUNT',true),
            ($3,$2,'KG','Kilogram','MASS',true)",
        )
        .bind(ea_uom)
        .bind(tenant)
        .bind(kg_uom)
        .execute(&admin)
        .await
        .expect("seed UOMs for test tenant");

        // Create item with base_uom = EA
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Component','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-GR-UOM-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");

        // Create conversion from KG to EA (1 KG = 10 EA)
        sqlx::query(
            "INSERT INTO item_uom_conversions(id,tenant_id,item_id,from_uom_id,to_uom_id,factor) VALUES($1,$2,$3,$4,$5,10.0)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(item)
        .bind(kg_uom)
        .bind(ea_uom)
        .execute(&admin)
        .await
        .expect("seed conversion");

        // Create supplier
        let supplier = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,$3,'Test Supplier')",
        )
        .bind(supplier)
        .bind(tenant)
        .bind(supplier.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed supplier");

        // Create PO with EA UOM
        let order_payload = json!({
            "supplier_id": supplier,
            "order_number": format!("PO-GR-UOM-{tenant}"),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Component",
                "quantity": "10",
                "unit_price": "4.50",
                "uom_id": ea_uom.to_string()
            }]
        });
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        let (status, response) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("gr-po-create"),
            Some(order_payload),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let order_id = response["id"].as_str().expect("order id").to_owned();

        // Approve PO
        let (approve_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{order_id}/approve"),
            &token,
            Some("gr-po-approve"),
            None,
        )
        .await;
        assert_eq!(approve_status, StatusCode::OK);

        // Test 1: GR with UOM matching PO line UOM (EA) - should succeed
        let gr_payload1 = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-MATCH-{tenant}"),
            "lines": [{
                "purchase_order_line_id": response["line_ids"][0].as_str().unwrap(),
                "warehouse_id": warehouse.to_string(),
                "quantity": "5",
                "uom_id": ea_uom.to_string(),
                "lot_number": "LOT-001",
                "serial_number": "SN-001",
                "expiry_date": "2025-12-31"
            }]
        });
        let (gr_status1, gr_response1) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("gr-create-1"),
            Some(gr_payload1),
        )
        .await;
        assert_eq!(
            gr_status1,
            StatusCode::CREATED,
            "GR with matching UOM should succeed"
        );

        // Verify stock balance was updated in base UOM (5 * 1 = 5 EA)
        let balance1: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("get stock balance");
        assert_eq!(balance1, "5.0000", "stock balance should be 5 EA");

        // Verify lot_number, serial_number, expiry_date stored
        let gr_line = sqlx::query(
            "SELECT lot_number, serial_number, expiry_date, uom_id FROM goods_receipt_lines WHERE tenant_id=$1 AND goods_receipt_id=$2",
        )
        .bind(tenant)
        .bind(gr_response1["id"].as_str().unwrap())
        .fetch_one(&admin)
        .await
        .expect("get GR line");
        assert_eq!(
            gr_line.get::<Option<String>, _>("lot_number"),
            Some("LOT-001".to_string())
        );
        assert_eq!(
            gr_line.get::<Option<String>, _>("serial_number"),
            Some("SN-001".to_string())
        );
        assert_eq!(
            gr_line.get::<Option<NaiveDate>, _>("expiry_date"),
            Some(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
        );
        assert_eq!(gr_line.get::<Option<Uuid>, _>("uom_id"), Some(ea_uom));

        // Test 2: GR with different valid UOM (KG) that converts to base UOM - should succeed
        // 3 KG = 30 EA (factor 10)
        let gr_payload2 = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-KG-{tenant}"),
            "lines": [{
                "purchase_order_line_id": response["line_ids"][0].as_str().unwrap(),
                "warehouse_id": warehouse.to_string(),
                "quantity": "3",
                "uom_id": kg_uom.to_string(),
                "lot_number": "LOT-002",
                "serial_number": null,
                "expiry_date": null
            }]
        });
        let (gr_status2, gr_response2) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("gr-create-2"),
            Some(gr_payload2),
        )
        .await;
        assert_eq!(
            gr_status2,
            StatusCode::CREATED,
            "GR with valid conversion UOM should succeed"
        );

        // Verify stock balance was updated in base UOM (30 EA more = 35 EA total)
        let balance2: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("get stock balance 2");
        assert_eq!(
            balance2, "35.0000",
            "stock balance should be 35 EA after 3 KG = 30 EA"
        );

        // Verify GR line has KG UOM stored
        let gr_line2 = sqlx::query(
            "SELECT uom_id, quantity::text FROM goods_receipt_lines WHERE tenant_id=$1 AND goods_receipt_id=$2",
        )
        .bind(tenant)
        .bind(gr_response2["id"].as_str().unwrap())
        .fetch_one(&admin)
        .await
        .expect("get GR line 2");
        assert_eq!(gr_line2.get::<Option<Uuid>, _>("uom_id"), Some(kg_uom));
        assert_eq!(
            gr_line2.get::<Option<String>, _>("quantity"),
            Some("3".to_string())
        );

        // Test 3: GR with invalid UOM (no conversion, not base_uom) - should fail
        let invalid_uom = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO units_of_measure(id,tenant_id,code,name,dimension,is_active) VALUES($1,$2,'PCS','Pieces','COUNT',true)",
        )
        .bind(invalid_uom)
        .bind(tenant)
        .execute(&admin)
        .await
        .expect("seed invalid UOM");

        let gr_payload3 = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-INVALID-{tenant}"),
            "lines": [{
                "purchase_order_line_id": response["line_ids"][0].as_str().unwrap(),
                "warehouse_id": warehouse.to_string(),
                "quantity": "2",
                "uom_id": invalid_uom.to_string()
            }]
        });
        let (gr_status3, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("gr-create-3"),
            Some(gr_payload3),
        )
        .await;
        assert_eq!(
            gr_status3,
            StatusCode::CONFLICT,
            "GR with invalid UOM should fail"
        );

        // Test 4: Serial number uniqueness - second GR with same serial should fail
        let gr_payload4 = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-DUP-SERIAL-{tenant}"),
            "lines": [{
                "purchase_order_line_id": response["line_ids"][0].as_str().unwrap(),
                "warehouse_id": warehouse.to_string(),
                "quantity": "1",
                "uom_id": ea_uom.to_string(),
                "serial_number": "SN-001"  // Same as first GR
            }]
        });
        let (gr_status4, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("gr-create-4"),
            Some(gr_payload4),
        )
        .await;
        assert_eq!(
            gr_status4,
            StatusCode::CONFLICT,
            "duplicate serial number should fail"
        );

        // Test 5: Expiry date in past should fail
        let gr_payload5 = json!({
            "purchase_order_id": order_id,
            "receipt_number": format!("GR-EXPIRED-{tenant}"),
            "lines": [{
                "purchase_order_line_id": response["line_ids"][0].as_str().unwrap(),
                "warehouse_id": warehouse.to_string(),
                "quantity": "1",
                "uom_id": ea_uom.to_string(),
                "expiry_date": "2020-01-01"  // Past date
            }]
        });
        let (gr_status5, _) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("gr-create-5"),
            Some(gr_payload5),
        )
        .await;
        assert_eq!(
            gr_status5,
            StatusCode::BAD_REQUEST,
            "past expiry date should fail"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

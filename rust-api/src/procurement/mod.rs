use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;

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
    async fn purchase_order_cancel_enforces_lifecycle_and_tenant_isolation() {
        use crate::test_support::{connect_pools, seed_identity, send_json};
        use axum::http::Method;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-cancel",
            &[
                "procurement.suppliers.read",
                "procurement.suppliers.create",
                "procurement.purchase_orders.read",
                "procurement.purchase_orders.create",
                "procurement.purchase_orders.approve",
                "procurement.purchase_orders.cancel",
                "procurement.goods_receipts.read",
                "procurement.goods_receipts.post",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        let app = Router::new()
            .merge(routes())
            .merge(crate::fulfillment::routes())
            .with_state(crate::AppState {
                database: Some(runtime.clone()),
                ..crate::AppState::default()
            });

        // Tenant B for cross-tenant isolation checks.
        let tenant_b = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Cancel tenant B',$2)")
            .bind(tenant_b)
            .bind(format!("cancel-b-{tenant_b}"))
            .execute(&admin)
            .await
            .expect("seed tenant B");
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
        sqlx::query("INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,'issuer','subject-b')")
            .bind(Uuid::new_v4()).bind(tenant_b).bind(user_b).execute(&admin).await
            .expect("link tenant B identity");

        let supplier = Uuid::new_v4();
        let item = Uuid::new_v4();
        let warehouse = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,'SUP-C','Cancel supplier')",
        )
        .bind(supplier)
        .bind(tenant)
        .execute(&admin)
        .await
        .expect("seed supplier");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,'SKU-C','Cancel item','EA')",
        )
        .bind(item).bind(tenant).execute(&admin).await.expect("seed item");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,'WH-C','Cancel warehouse')",
        )
        .bind(warehouse).bind(tenant).execute(&admin).await.expect("seed warehouse");

        // Create a draft purchase order.
        let create_payload = json!({
            "supplier_id": supplier,
            "order_number": format!("PO-CANCEL-{tenant}"),
            "currency": "MMK",
            "lines": [{
                "item_id": item,
                "description": "Widget",
                "quantity": "10",
                "unit_price": "5.00"
            }]
        });
        let (create_status, created) = send_json(
            &app,
            Method::POST,
            "/procurement/purchase-orders",
            &token,
            Some("cancel-po-create-001"),
            Some(create_payload),
        )
        .await;
        assert_eq!(create_status, StatusCode::CREATED);
        let po_id = created["id"].as_str().expect("po id").to_owned();

        // Approve the PO.
        let (approve_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{po_id}/approve"),
            &token,
            Some("cancel-po-approve-001"),
            None,
        )
        .await;
        assert_eq!(approve_status, StatusCode::OK);

        // Cancel the approved PO.
        let (cancel_status, cancelled) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{po_id}/cancel"),
            &token,
            Some("cancel-po-cancel-001"),
            None,
        )
        .await;
        assert_eq!(cancel_status, StatusCode::OK);
        assert_eq!(cancelled["status"], "CANCELLED");

        // Idempotent re-cancel with the same key returns the same cancelled PO.
        let (replay_status, replayed) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{po_id}/cancel"),
            &token,
            Some("cancel-po-cancel-001"),
            None,
        )
        .await;
        assert_eq!(replay_status, StatusCode::OK);
        assert_eq!(replayed["id"], cancelled["id"]);

        // A new key on an already-cancelled PO returns CONFLICT.
        let (new_key_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{po_id}/cancel"),
            &token,
            Some("cancel-po-cancel-002"),
            None,
        )
        .await;
        assert_eq!(new_key_status, StatusCode::CONFLICT);

        // Cancel a non-existent PO returns NOT_FOUND.
        let (not_found_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{}", Uuid::new_v4()),
            &token,
            Some("cancel-po-nonexistent-001"),
            None,
        )
        .await;
        assert_eq!(not_found_status, StatusCode::NOT_FOUND);

        // Cross-tenant: tenant_a's token cannot cancel tenant_b's PO (RLS filters).
        // Seed a tenant_b PO directly and use the existing token (RLS enforces tenant_id).
        let supplier_b = Uuid::new_v4();
        let order_b = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,'SUP-B','Tenant B supplier')",
        )
        .bind(supplier_b).bind(tenant_b).execute(&admin).await.expect("seed tenant B supplier");
        sqlx::query(
            "INSERT INTO purchase_orders(id,tenant_id,supplier_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','APPROVED',$5)",
        )
        .bind(order_b).bind(tenant_b).bind(supplier_b).bind(format!("PO-B-{order_b}")).bind(user_b)
        .execute(&admin).await.expect("seed tenant B purchase order");
        sqlx::query(
            "INSERT INTO purchase_order_lines(id,tenant_id,purchase_order_id,line_number,item_id,description,quantity_ordered,unit_price)
             SELECT $1,$2,$3,1,$4,'Widget','10::numeric','5.00::numeric' WHERE EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$4 AND is_active)",
        )
        .bind(Uuid::new_v4()).bind(tenant_b).bind(order_b).bind(item).execute(&admin).await.expect("seed tenant B PO line");

        let (foreign_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/procurement/purchase-orders/{order_b}/cancel"),
            &token,
            Some("cancel-po-foreign-001"),
            None,
        )
        .await;
        assert_eq!(foreign_status, StatusCode::NOT_FOUND);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

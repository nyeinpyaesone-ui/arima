use axum::{
    Router,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;
#[cfg(test)]
use axum::http::StatusCode;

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
    use super::*;
    use serde_json::json;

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
}

#[cfg(test)]
mod goods_receipt_lifecycle_tests {
    use super::routes;
    use crate::auth::TEST_AUTH_ENV_LOCK;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{
        Router,
        http::{Method, StatusCode},
    };
    use serde_json::{Value, json};
    use sqlx::PgPool;
    use uuid::Uuid;

    struct Fixture {
        warehouse: Uuid,
        item: Uuid,
        order: Uuid,
        line: Uuid,
    }

    async fn seed_fixture(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        ordered: &str,
        status: &str,
        warehouse_active: bool,
        item_active: bool,
    ) -> Fixture {
        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        let supplier = Uuid::new_v4();
        let order = Uuid::new_v4();
        let line = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name,is_active)
             VALUES($1,$2,$3,'Procurement warehouse',$4)",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(format!("WH-{}", warehouse.simple()))
        .bind(warehouse_active)
        .execute(admin)
        .await
        .expect("seed warehouse fixture");

        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom,is_active)
             VALUES($1,$2,$3,'Component','EA',$4)",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-{}", item.simple()))
        .bind(item_active)
        .execute(admin)
        .await
        .expect("seed inventory item fixture");

        sqlx::query(
            "INSERT INTO suppliers(id,tenant_id,code,name)
             VALUES($1,$2,$3,'Fixture supplier')",
        )
        .bind(supplier)
        .bind(tenant)
        .bind(format!("SUP-{}", supplier.simple()))
        .execute(admin)
        .await
        .expect("seed supplier fixture");

        sqlx::query(
            "INSERT INTO purchase_orders
             (id,tenant_id,supplier_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK',$5,$6)",
        )
        .bind(order)
        .bind(tenant)
        .bind(supplier)
        .bind(format!("PO-{}", order.simple()))
        .bind(status)
        .bind(user)
        .execute(admin)
        .await
        .expect("seed purchase order fixture");

        sqlx::query(
            "INSERT INTO purchase_order_lines
             (id,tenant_id,purchase_order_id,line_number,item_id,description,quantity_ordered,unit_price)
             VALUES($1,$2,$3,1,$4,'Fixture component',$5::numeric,'4.50'::numeric)",
        )
        .bind(line)
        .bind(tenant)
        .bind(order)
        .bind(item)
        .bind(ordered)
        .execute(admin)
        .await
        .expect("seed purchase order line fixture");

        Fixture {
            warehouse,
            item,
            order,
            line,
        }
    }

    async fn seed_foreign_tenant(admin: &PgPool) -> (Uuid, Uuid) {
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();

        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Foreign procurement tenant',$2)")
            .bind(tenant)
            .bind(format!("foreign-{tenant}"))
            .execute(admin)
            .await
            .expect("seed foreign tenant");

        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','Foreign fixture user')",
        )
        .bind(user)
        .bind(tenant)
        .bind(format!("{user}@example.test"))
        .execute(admin)
        .await
        .expect("seed foreign user");

        (tenant, user)
    }

    fn receipt_payload(
        order: Uuid,
        line: Uuid,
        warehouse: Uuid,
        quantity: &str,
        receipt_number: &str,
    ) -> Value {
        json!({
            "purchase_order_id": order,
            "receipt_number": receipt_number,
            "lines": [{
                "purchase_order_line_id": line,
                "warehouse_id": warehouse,
                "quantity": quantity
            }]
        })
    }

    async fn warm_oidc(app: &Router, token: &str) -> Value {
        let (status, body) = send_json(
            app,
            Method::GET,
            "/procurement/goods-receipts",
            token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.is_array(), "goods receipt list must be a JSON array");
        body
    }

    async fn idempotency_count(admin: &PgPool, tenant: Uuid, key: &str) -> i64 {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1 AND key=$2",
        )
        .bind(tenant)
        .bind(key)
        .fetch_one(admin)
        .await
        .expect("count idempotency keys")
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Snapshot {
        receipts: i64,
        receipt_lines: i64,
        movements: i64,
        movement_quantity_sum: String,
        balance_rows: i64,
        line_received: String,
        order_status: String,
        receipt_audits: i64,
        idempotency_rows: i64,
        balance_on_hand: Option<String>,
        balance_reserved: Option<String>,
    }

    async fn snapshot(admin: &PgPool, tenant: Uuid, fixture: &Fixture) -> Snapshot {
        let receipts =
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goods_receipts WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(admin)
                .await
                .expect("count goods receipts");

        let receipt_lines = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM goods_receipt_lines WHERE tenant_id=$1",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("count goods receipt lines");

        let movements =
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM stock_movements WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(admin)
                .await
                .expect("count stock movements");

        let movement_quantity_sum = sqlx::query_scalar::<_, String>(
            "SELECT COALESCE(SUM(quantity),0)::numeric(20,4)::text
             FROM stock_movements WHERE tenant_id=$1",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("sum stock movement quantities");

        let balance_rows =
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM stock_balances WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(admin)
                .await
                .expect("count stock balances");

        let line_received = sqlx::query_scalar::<_, String>(
            "SELECT quantity_received::text
             FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(fixture.line)
        .fetch_one(admin)
        .await
        .expect("read purchase order line received quantity");

        let order_status = sqlx::query_scalar::<_, String>(
            "SELECT status FROM purchase_orders WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(fixture.order)
        .fetch_one(admin)
        .await
        .expect("read purchase order status");

        let receipt_audits = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='goods_receipt.posted'",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("count goods receipt audits");

        let idempotency_rows = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("count idempotency rows");

        let balance_on_hand = sqlx::query_scalar::<_, String>(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(fixture.warehouse)
        .bind(fixture.item)
        .fetch_optional(admin)
        .await
        .expect("read stock balance on hand");

        let balance_reserved = sqlx::query_scalar::<_, String>(
            "SELECT quantity_reserved::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(fixture.warehouse)
        .bind(fixture.item)
        .fetch_optional(admin)
        .await
        .expect("read stock balance reserved");

        Snapshot {
            receipts,
            receipt_lines,
            movements,
            movement_quantity_sum,
            balance_rows,
            line_received,
            order_status,
            receipt_audits,
            idempotency_rows,
            balance_on_hand,
            balance_reserved,
        }
    }

    #[tokio::test]
    async fn goods_receipt_posts_stock_balance_audit_replays_idempotency_and_rejects_cumulative_over_receipt()
     {
        let _guard = TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-gr-lifecycle",
            &[
                "procurement.goods_receipts.post",
                "procurement.goods_receipts.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let fixture = seed_fixture(&admin, tenant, user, "10", "APPROVED", true, true).await;
        let app = Router::new().merge(routes()).with_state(crate::AppState {
            database: Some(runtime.clone()),
            ..crate::AppState::default()
        });

        let initial_list = warm_oidc(&app, &token).await;
        assert_eq!(initial_list, json!([]));

        let receipt_number_1 = format!("GR-1-{}", Uuid::new_v4().simple());
        let first_payload = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "6",
            &receipt_number_1,
        );
        let (first_status, first_receipt) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-lifecycle-post-001"),
            Some(first_payload.clone()),
        )
        .await;
        assert_eq!(first_status, StatusCode::CREATED);
        assert_eq!(first_receipt.as_object().expect("receipt object").len(), 5);
        assert_eq!(first_receipt["receipt_number"], json!(receipt_number_1));
        assert_eq!(
            first_receipt["purchase_order_id"],
            json!(fixture.order.to_string())
        );
        assert_eq!(first_receipt["status"], "POSTED");
        assert_eq!(first_receipt["purchase_order_status"], "PARTIALLY_RECEIVED");
        let receipt_id = first_receipt["id"]
            .as_str()
            .expect("goods receipt id")
            .to_owned();
        let receipt_uuid = Uuid::parse_str(&receipt_id).expect("receipt id must be uuid");

        let receipt_row: (String, String, Uuid) = sqlx::query_as(
            "SELECT receipt_number,status,received_by
             FROM goods_receipts WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(receipt_uuid)
        .fetch_one(&admin)
        .await
        .expect("read posted goods receipt");
        assert_eq!(
            receipt_row,
            (receipt_number_1.clone(), "POSTED".to_owned(), user)
        );

        let receipt_line: (Uuid, Uuid, String, Uuid) = sqlx::query_as(
            "SELECT warehouse_id,item_id,quantity::text,stock_movement_id
             FROM goods_receipt_lines
             WHERE tenant_id=$1 AND goods_receipt_id=$2",
        )
        .bind(tenant)
        .bind(receipt_uuid)
        .fetch_one(&admin)
        .await
        .expect("read posted goods receipt line");
        assert_eq!(receipt_line.0, fixture.warehouse);
        assert_eq!(receipt_line.1, fixture.item);
        assert_eq!(receipt_line.2, "6.0000");
        let movement_uuid = receipt_line.3;

        let movement: (String, String, String, String, Uuid, String) = sqlx::query_as(
            "SELECT movement_type,direction,quantity::text,source_type,created_by,source_id
             FROM stock_movements WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(movement_uuid)
        .fetch_one(&admin)
        .await
        .expect("read posted stock movement");
        assert_eq!(movement.0, "RECEIPT");
        assert_eq!(movement.1, "IN");
        assert_eq!(movement.2, "6.0000");
        assert_eq!(movement.3, "PROCUREMENT_RECEIPT");
        assert_eq!(movement.4, user);
        assert_eq!(movement.5, receipt_id);

        let balance: (String, String) = sqlx::query_as(
            "SELECT quantity_on_hand::text,quantity_reserved::text
             FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(fixture.warehouse)
        .bind(fixture.item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance");
        assert_eq!(balance, ("6.0000".to_owned(), "0.0000".to_owned()));

        let reconciliation: (String, String, String) = sqlx::query_as(
            "SELECT b.quantity_on_hand::text,
                    COALESCE((SELECT SUM(CASE WHEN m.direction='IN' THEN m.quantity ELSE -m.quantity END)
                              FROM stock_movements m
                              WHERE m.tenant_id=b.tenant_id
                                AND m.warehouse_id=b.warehouse_id
                                AND m.item_id=b.item_id),0)::numeric(20,4)::text,
                    COALESCE((SELECT SUM(r.quantity)
                              FROM stock_reservations r
                              WHERE r.tenant_id=b.tenant_id
                                AND r.warehouse_id=b.warehouse_id
                                AND r.item_id=b.item_id
                                AND r.status='ACTIVE'),0)::numeric(20,4)::text
             FROM stock_balances b
             WHERE b.tenant_id=$1 AND b.warehouse_id=$2 AND b.item_id=$3",
        )
        .bind(tenant)
        .bind(fixture.warehouse)
        .bind(fixture.item)
        .fetch_one(&admin)
        .await
        .expect("reconcile stock balance with movement and reservation ledgers");
        assert_eq!(
            reconciliation,
            (
                "6.0000".to_owned(),
                "6.0000".to_owned(),
                "0.0000".to_owned()
            )
        );

        let line_received: String = sqlx::query_scalar(
            "SELECT quantity_received::text
             FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(fixture.line)
        .fetch_one(&admin)
        .await
        .expect("read received quantity");
        assert_eq!(line_received, "6.0000");

        let order_status: String =
            sqlx::query_scalar("SELECT status FROM purchase_orders WHERE tenant_id=$1 AND id=$2")
                .bind(tenant)
                .bind(fixture.order)
                .fetch_one(&admin)
                .await
                .expect("read purchase order status");
        assert_eq!(order_status, "PARTIALLY_RECEIVED");

        let audit_row: (String, String, Uuid) = sqlx::query_as(
            "SELECT action,entity_type,actor_user_id
             FROM audit_events WHERE tenant_id=$1 AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&receipt_id)
        .fetch_one(&admin)
        .await
        .expect("read goods receipt audit event");
        assert_eq!(audit_row.0, "goods_receipt.posted");
        assert_eq!(audit_row.1, "goods_receipt");
        assert_eq!(audit_row.2, user);
        let audit_data: Value = sqlx::query_scalar(
            "SELECT event_data FROM audit_events WHERE tenant_id=$1 AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&receipt_id)
        .fetch_one(&admin)
        .await
        .expect("read goods receipt audit payload");
        assert_eq!(audit_data, first_receipt);

        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='goods_receipt.posted'",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count goods receipt audits");
        assert_eq!(audit_count, 1);

        let idem_row: (String, Option<i32>, Option<Value>) = sqlx::query_as(
            "SELECT request_hash,response_status,response_body
             FROM idempotency_keys WHERE tenant_id=$1 AND key=$2",
        )
        .bind(tenant)
        .bind("proc-gr-lifecycle-post-001")
        .fetch_one(&admin)
        .await
        .expect("read completed idempotency row");
        assert_eq!(idem_row.0.len(), 64);
        assert!(
            idem_row
                .0
                .chars()
                .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch)),
            "request hash must be lowercase hex"
        );
        assert_eq!(idem_row.1, Some(201));
        assert_eq!(idem_row.2.as_ref(), Some(&first_receipt));

        let (list_status, list_body) = send_json(
            &app,
            Method::GET,
            "/procurement/goods-receipts",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(list_status, StatusCode::OK);
        let entries = list_body.as_array().expect("receipt list");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["id"], json!(receipt_id));
        assert_eq!(entries[0]["receipt_number"], json!(receipt_number_1));
        assert_eq!(
            entries[0]["purchase_order_id"],
            json!(fixture.order.to_string())
        );
        assert_eq!(entries[0]["status"], "POSTED");
        assert!(entries[0]["received_at"].as_str().is_some());
        let listed_lines = entries[0]["lines"].as_array().expect("listed lines");
        assert_eq!(listed_lines.len(), 1);
        assert_eq!(listed_lines[0]["item_id"], json!(fixture.item.to_string()));
        assert_eq!(listed_lines[0]["quantity"], "6.0000");
        assert_eq!(
            listed_lines[0]["warehouse_id"],
            json!(fixture.warehouse.to_string())
        );

        let after_first = snapshot(&admin, tenant, &fixture).await;
        assert_eq!(after_first.receipts, 1);
        assert_eq!(after_first.receipt_lines, 1);
        assert_eq!(after_first.movements, 1);
        assert_eq!(after_first.movement_quantity_sum, "6.0000");
        assert_eq!(after_first.balance_rows, 1);
        assert_eq!(after_first.line_received, "6.0000");
        assert_eq!(after_first.order_status, "PARTIALLY_RECEIVED");
        assert_eq!(after_first.receipt_audits, 1);
        assert_eq!(after_first.idempotency_rows, 1);
        assert_eq!(after_first.balance_on_hand.as_deref(), Some("6.0000"));
        assert_eq!(after_first.balance_reserved.as_deref(), Some("0.0000"));

        let (replay_status, replay_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-lifecycle-post-001"),
            Some(first_payload),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay_body, first_receipt);
        assert_eq!(snapshot(&admin, tenant, &fixture).await, after_first);

        let conflicting_payload = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "1",
            &format!("GR-CONFLICT-{}", Uuid::new_v4().simple()),
        );
        let (conflict_status, conflict_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-lifecycle-post-001"),
            Some(conflicting_payload),
        )
        .await;
        assert_eq!(conflict_status, StatusCode::CONFLICT);
        assert_eq!(conflict_body["detail"], "idempotency conflict");
        assert_eq!(snapshot(&admin, tenant, &fixture).await, after_first);

        let over_key = "proc-gr-lifecycle-over-001";
        let over_payload = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "5",
            &format!("GR-OVER-{}", Uuid::new_v4().simple()),
        );
        let (over_status, over_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(over_key),
            Some(over_payload),
        )
        .await;
        assert_eq!(over_status, StatusCode::CONFLICT);
        assert_eq!(
            over_body["detail"],
            "receipt quantity must be positive and cannot exceed the remaining ordered quantity"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, after_first);
        assert_eq!(idempotency_count(&admin, tenant, over_key).await, 0);

        let final_number = format!("GR-FINAL-{}", Uuid::new_v4().simple());
        let final_payload = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "4",
            &final_number,
        );
        let (final_status, final_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("proc-gr-lifecycle-post-002"),
            Some(final_payload),
        )
        .await;
        assert_eq!(final_status, StatusCode::CREATED);
        assert_eq!(final_body["receipt_number"], json!(final_number));
        assert_eq!(final_body["status"], "POSTED");
        assert_eq!(final_body["purchase_order_status"], "RECEIVED");

        let final_snapshot = snapshot(&admin, tenant, &fixture).await;
        assert_eq!(final_snapshot.receipts, 2);
        assert_eq!(final_snapshot.receipt_lines, 2);
        assert_eq!(final_snapshot.movements, 2);
        assert_eq!(final_snapshot.movement_quantity_sum, "10.0000");
        assert_eq!(final_snapshot.balance_rows, 1);
        assert_eq!(final_snapshot.line_received, "10.0000");
        assert_eq!(final_snapshot.order_status, "RECEIVED");
        assert_eq!(final_snapshot.receipt_audits, 2);
        assert_eq!(final_snapshot.idempotency_rows, 2);
        assert_eq!(final_snapshot.balance_on_hand.as_deref(), Some("10.0000"));
        assert_eq!(final_snapshot.balance_reserved.as_deref(), Some("0.0000"));

        let received_key = "proc-gr-lifecycle-received-001";
        let received_payload = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "1",
            &format!("GR-RECEIVED-{}", Uuid::new_v4().simple()),
        );
        let (received_status, received_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(received_key),
            Some(received_payload),
        )
        .await;
        assert_eq!(received_status, StatusCode::CONFLICT);
        assert_eq!(
            received_body["detail"],
            "only approved purchase orders can receive goods"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, final_snapshot);
        assert_eq!(idempotency_count(&admin, tenant, received_key).await, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn goods_receipt_concurrent_posts_cannot_over_receive() {
        let _guard = TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-gr-concurrent",
            &[
                "procurement.goods_receipts.post",
                "procurement.goods_receipts.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let fixture = seed_fixture(&admin, tenant, user, "10", "APPROVED", true, true).await;
        let app = Router::new().merge(routes()).with_state(crate::AppState {
            database: Some(runtime.clone()),
            ..crate::AppState::default()
        });

        let initial_list = warm_oidc(&app, &token).await;
        assert_eq!(initial_list, json!([]));

        let key_a = "proc-gr-concurrent-001";
        let key_b = "proc-gr-concurrent-002";
        let payload_a = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "6",
            &format!("GR-CA-{}", Uuid::new_v4().simple()),
        );
        let payload_b = receipt_payload(
            fixture.order,
            fixture.line,
            fixture.warehouse,
            "6",
            &format!("GR-CB-{}", Uuid::new_v4().simple()),
        );

        let ((status_a, body_a), (status_b, body_b)) = tokio::join!(
            send_json(
                &app,
                Method::POST,
                "/procurement/goods-receipts",
                &token,
                Some(key_a),
                Some(payload_a),
            ),
            send_json(
                &app,
                Method::POST,
                "/procurement/goods-receipts",
                &token,
                Some(key_b),
                Some(payload_b),
            )
        );

        assert!(
            (status_a == StatusCode::CREATED && status_b == StatusCode::CONFLICT)
                || (status_a == StatusCode::CONFLICT && status_b == StatusCode::CREATED),
            "exactly one concurrent receipt must succeed: a=({status_a}) {body_a}, b=({status_b}) {body_b}"
        );

        let (winner_body, winner_key, loser_body, loser_key) = if status_a == StatusCode::CREATED {
            (&body_a, key_a, &body_b, key_b)
        } else {
            (&body_b, key_b, &body_a, key_a)
        };
        assert_eq!(winner_body["status"], "POSTED");
        assert_eq!(winner_body["purchase_order_status"], "PARTIALLY_RECEIVED");
        assert_eq!(
            loser_body["detail"],
            "receipt quantity must be positive and cannot exceed the remaining ordered quantity"
        );
        let winner_receipt_id =
            Uuid::parse_str(winner_body["id"].as_str().expect("winner receipt id"))
                .expect("winner receipt id must be uuid");

        let after_concurrent = snapshot(&admin, tenant, &fixture).await;
        assert_eq!(after_concurrent.receipts, 1);
        assert_eq!(after_concurrent.receipt_lines, 1);
        assert_eq!(after_concurrent.movements, 1);
        assert_eq!(after_concurrent.movement_quantity_sum, "6.0000");
        assert_eq!(after_concurrent.balance_rows, 1);
        assert_eq!(after_concurrent.line_received, "6.0000");
        assert_eq!(after_concurrent.order_status, "PARTIALLY_RECEIVED");
        assert_eq!(after_concurrent.receipt_audits, 1);
        assert_eq!(after_concurrent.idempotency_rows, 1);
        assert_eq!(after_concurrent.balance_on_hand.as_deref(), Some("6.0000"));
        assert_eq!(after_concurrent.balance_reserved.as_deref(), Some("0.0000"));

        let stored_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM goods_receipts WHERE tenant_id=$1 AND purchase_order_id=$2",
        )
        .bind(tenant)
        .bind(fixture.order)
        .fetch_one(&admin)
        .await
        .expect("read concurrent winner receipt");
        assert_eq!(stored_id, winner_receipt_id);
        assert_eq!(idempotency_count(&admin, tenant, winner_key).await, 1);
        assert_eq!(idempotency_count(&admin, tenant, loser_key).await, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn goods_receipt_rejections_roll_back_and_isolate_tenants() {
        let _guard = TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "procurement-gr-rejections",
            &[
                "procurement.goods_receipts.post",
                "procurement.goods_receipts.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let fixture = seed_fixture(&admin, tenant, user, "10", "APPROVED", true, true).await;
        let second_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO purchase_order_lines
             (id,tenant_id,purchase_order_id,line_number,item_id,description,quantity_ordered,unit_price)
             VALUES($1,$2,$3,2,$4,'Second component','10'::numeric,'4.50'::numeric)",
        )
        .bind(second_line)
        .bind(tenant)
        .bind(fixture.order)
        .bind(fixture.item)
        .execute(&admin)
        .await
        .expect("seed second purchase order line");

        let inactive_warehouse_fixture =
            seed_fixture(&admin, tenant, user, "10", "APPROVED", false, true).await;
        let inactive_item_fixture =
            seed_fixture(&admin, tenant, user, "10", "APPROVED", true, false).await;
        let draft_fixture = seed_fixture(&admin, tenant, user, "10", "DRAFT", true, true).await;
        let duplicate_fixture =
            seed_fixture(&admin, tenant, user, "10", "APPROVED", true, true).await;
        let duplicate_receipt_number = format!("GR-EXISTING-{}", Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO goods_receipts
             (id,tenant_id,purchase_order_id,receipt_number,status,received_by)
             VALUES($1,$2,$3,$4,'POSTED',$5)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(duplicate_fixture.order)
        .bind(&duplicate_receipt_number)
        .bind(user)
        .execute(&admin)
        .await
        .expect("seed existing goods receipt number");

        let (foreign_tenant_id, foreign_user_id) = seed_foreign_tenant(&admin).await;
        let foreign_fixture = seed_fixture(
            &admin,
            foreign_tenant_id,
            foreign_user_id,
            "10",
            "APPROVED",
            true,
            true,
        )
        .await;

        let app = Router::new().merge(routes()).with_state(crate::AppState {
            database: Some(runtime.clone()),
            ..crate::AppState::default()
        });
        let existing_list = warm_oidc(&app, &token).await;
        assert_eq!(
            existing_list.as_array().expect("goods receipt list").len(),
            1
        );

        let active_before = snapshot(&admin, tenant, &fixture).await;
        let inactive_warehouse_before = snapshot(&admin, tenant, &inactive_warehouse_fixture).await;
        let inactive_item_before = snapshot(&admin, tenant, &inactive_item_fixture).await;
        let draft_before = snapshot(&admin, tenant, &draft_fixture).await;
        let duplicate_before = snapshot(&admin, tenant, &duplicate_fixture).await;
        let foreign_before = snapshot(&admin, foreign_tenant_id, &foreign_fixture).await;

        // Missing Idempotency-Key header.
        let (missing_key_status, missing_key_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            None,
            Some(receipt_payload(
                fixture.order,
                fixture.line,
                fixture.warehouse,
                "1",
                &format!("GR-NOKEY-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(missing_key_status, StatusCode::BAD_REQUEST);
        assert_eq!(missing_key_body["detail"], "Idempotency-Key required");
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);

        // Too-short Idempotency-Key header.
        let (short_key_status, short_key_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some("short"),
            Some(receipt_payload(
                fixture.order,
                fixture.line,
                fixture.warehouse,
                "1",
                &format!("GR-SHORT-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(short_key_status, StatusCode::BAD_REQUEST);
        assert_eq!(short_key_body["detail"], "Idempotency-Key required");
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(idempotency_count(&admin, tenant, "short").await, 0);

        // Blank receipt number validation.
        let blank_key = "proc-gr-reject-blank-001";
        let (blank_status, blank_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(blank_key),
            Some(json!({
                "purchase_order_id": fixture.order,
                "receipt_number": "   ",
                "lines": [{
                    "purchase_order_line_id": fixture.line,
                    "warehouse_id": fixture.warehouse,
                    "quantity": "1"
                }]
            })),
        )
        .await;
        assert_eq!(blank_status, StatusCode::BAD_REQUEST);
        assert_eq!(
            blank_body["detail"],
            "receipt number and 1..=500 lines are required"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(idempotency_count(&admin, tenant, blank_key).await, 0);

        // Duplicate purchase order line in one receipt.
        let duplicate_line_key = "proc-gr-reject-duplicate-line-001";
        let (duplicate_line_status, duplicate_line_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(duplicate_line_key),
            Some(json!({
                "purchase_order_id": fixture.order,
                "receipt_number": format!("GR-DUPLINE-{}", Uuid::new_v4().simple()),
                "lines": [
                    {
                        "purchase_order_line_id": fixture.line,
                        "warehouse_id": fixture.warehouse,
                        "quantity": "1"
                    },
                    {
                        "purchase_order_line_id": fixture.line,
                        "warehouse_id": fixture.warehouse,
                        "quantity": "2"
                    }
                ]
            })),
        )
        .await;
        assert_eq!(duplicate_line_status, StatusCode::BAD_REQUEST);
        assert_eq!(
            duplicate_line_body["detail"],
            "a purchase order line may appear only once per receipt"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(
            idempotency_count(&admin, tenant, duplicate_line_key).await,
            0
        );

        // Non-approved purchase order status.
        let draft_key = "proc-gr-reject-draft-001";
        let (draft_status, draft_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(draft_key),
            Some(receipt_payload(
                draft_fixture.order,
                draft_fixture.line,
                draft_fixture.warehouse,
                "1",
                &format!("GR-DRAFT-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(draft_status, StatusCode::CONFLICT);
        assert_eq!(
            draft_body["detail"],
            "only approved purchase orders can receive goods"
        );
        assert_eq!(snapshot(&admin, tenant, &draft_fixture).await, draft_before);
        assert_eq!(idempotency_count(&admin, tenant, draft_key).await, 0);

        // Cross-tenant purchase order reference.
        let foreign_order_key = "proc-gr-reject-foreign-order-001";
        let (foreign_order_status, foreign_order_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(foreign_order_key),
            Some(receipt_payload(
                foreign_fixture.order,
                foreign_fixture.line,
                fixture.warehouse,
                "1",
                &format!("GR-FOREIGN-PO-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(foreign_order_status, StatusCode::NOT_FOUND);
        assert_eq!(foreign_order_body["detail"], "purchase order not found");
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(
            snapshot(&admin, foreign_tenant_id, &foreign_fixture).await,
            foreign_before
        );
        assert_eq!(
            idempotency_count(&admin, tenant, foreign_order_key).await,
            0
        );

        // Cross-tenant purchase order line reference.
        let foreign_line_key = "proc-gr-reject-foreign-line-001";
        let (foreign_line_status, foreign_line_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(foreign_line_key),
            Some(receipt_payload(
                fixture.order,
                foreign_fixture.line,
                fixture.warehouse,
                "1",
                &format!("GR-FOREIGN-LINE-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(foreign_line_status, StatusCode::NOT_FOUND);
        assert_eq!(foreign_line_body["detail"], "purchase order line not found");
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(
            snapshot(&admin, foreign_tenant_id, &foreign_fixture).await,
            foreign_before
        );
        assert_eq!(idempotency_count(&admin, tenant, foreign_line_key).await, 0);

        // Cross-tenant warehouse reference.
        let foreign_warehouse_key = "proc-gr-reject-foreign-warehouse-001";
        let (foreign_warehouse_status, foreign_warehouse_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(foreign_warehouse_key),
            Some(receipt_payload(
                fixture.order,
                fixture.line,
                foreign_fixture.warehouse,
                "1",
                &format!("GR-FOREIGN-WH-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(foreign_warehouse_status, StatusCode::CONFLICT);
        assert_eq!(
            foreign_warehouse_body["detail"],
            "goods receipt line rejected"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        assert_eq!(
            snapshot(&admin, foreign_tenant_id, &foreign_fixture).await,
            foreign_before
        );
        assert_eq!(
            idempotency_count(&admin, tenant, foreign_warehouse_key).await,
            0
        );

        // Inactive warehouse rejection.
        let inactive_warehouse_key = "proc-gr-reject-inactive-warehouse-001";
        let (inactive_warehouse_status, inactive_warehouse_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(inactive_warehouse_key),
            Some(receipt_payload(
                inactive_warehouse_fixture.order,
                inactive_warehouse_fixture.line,
                inactive_warehouse_fixture.warehouse,
                "1",
                &format!("GR-INACTIVE-WH-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(inactive_warehouse_status, StatusCode::CONFLICT);
        assert_eq!(
            inactive_warehouse_body["detail"],
            "goods receipt line rejected"
        );
        assert_eq!(
            snapshot(&admin, tenant, &inactive_warehouse_fixture).await,
            inactive_warehouse_before
        );
        assert_eq!(
            idempotency_count(&admin, tenant, inactive_warehouse_key).await,
            0
        );

        // Inactive item rejection.
        let inactive_item_key = "proc-gr-reject-inactive-item-001";
        let (inactive_item_status, inactive_item_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(inactive_item_key),
            Some(receipt_payload(
                inactive_item_fixture.order,
                inactive_item_fixture.line,
                inactive_item_fixture.warehouse,
                "1",
                &format!("GR-INACTIVE-ITEM-{}", Uuid::new_v4().simple()),
            )),
        )
        .await;
        assert_eq!(inactive_item_status, StatusCode::CONFLICT);
        assert_eq!(inactive_item_body["detail"], "goods receipt line rejected");
        assert_eq!(
            snapshot(&admin, tenant, &inactive_item_fixture).await,
            inactive_item_before
        );
        assert_eq!(
            idempotency_count(&admin, tenant, inactive_item_key).await,
            0
        );

        // Duplicate receipt number.
        let duplicate_number_key = "proc-gr-reject-duplicate-number-001";
        let (duplicate_number_status, duplicate_number_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(duplicate_number_key),
            Some(receipt_payload(
                duplicate_fixture.order,
                duplicate_fixture.line,
                duplicate_fixture.warehouse,
                "2",
                &duplicate_receipt_number,
            )),
        )
        .await;
        assert_eq!(duplicate_number_status, StatusCode::CONFLICT);
        assert_eq!(
            duplicate_number_body["detail"],
            "receipt number already exists or receipt is invalid"
        );
        assert_eq!(
            snapshot(&admin, tenant, &duplicate_fixture).await,
            duplicate_before
        );
        assert_eq!(
            idempotency_count(&admin, tenant, duplicate_number_key).await,
            0
        );

        // Multi-line rollback: first line succeeds inside the transaction, second
        // line exceeds remaining ordered quantity.
        let multi_over_key = "proc-gr-reject-multi-over-001";
        let (multi_over_status, multi_over_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(multi_over_key),
            Some(json!({
                "purchase_order_id": fixture.order,
                "receipt_number": format!("GR-MULTI-OVER-{}", Uuid::new_v4().simple()),
                "lines": [
                    {
                        "purchase_order_line_id": fixture.line,
                        "warehouse_id": fixture.warehouse,
                        "quantity": "3"
                    },
                    {
                        "purchase_order_line_id": second_line,
                        "warehouse_id": fixture.warehouse,
                        "quantity": "11"
                    }
                ]
            })),
        )
        .await;
        assert_eq!(multi_over_status, StatusCode::CONFLICT);
        assert_eq!(
            multi_over_body["detail"],
            "receipt quantity must be positive and cannot exceed the remaining ordered quantity"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        let second_line_received: String = sqlx::query_scalar(
            "SELECT quantity_received::text
             FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(second_line)
        .fetch_one(&admin)
        .await
        .expect("read second line received quantity");
        assert_eq!(second_line_received, "0.0000");
        assert_eq!(idempotency_count(&admin, tenant, multi_over_key).await, 0);

        // Multi-line rollback: first line commits movement/balance/PO updates
        // inside the transaction, second line fails on inactive warehouse.
        let multi_warehouse_key = "proc-gr-reject-multi-warehouse-001";
        let (multi_warehouse_status, multi_warehouse_body) = send_json(
            &app,
            Method::POST,
            "/procurement/goods-receipts",
            &token,
            Some(multi_warehouse_key),
            Some(json!({
                "purchase_order_id": fixture.order,
                "receipt_number": format!("GR-MULTI-WH-{}", Uuid::new_v4().simple()),
                "lines": [
                    {
                        "purchase_order_line_id": fixture.line,
                        "warehouse_id": fixture.warehouse,
                        "quantity": "3"
                    },
                    {
                        "purchase_order_line_id": second_line,
                        "warehouse_id": inactive_warehouse_fixture.warehouse,
                        "quantity": "2"
                    }
                ]
            })),
        )
        .await;
        assert_eq!(multi_warehouse_status, StatusCode::CONFLICT);
        assert_eq!(
            multi_warehouse_body["detail"],
            "goods receipt line rejected"
        );
        assert_eq!(snapshot(&admin, tenant, &fixture).await, active_before);
        let second_line_received: String = sqlx::query_scalar(
            "SELECT quantity_received::text
             FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(second_line)
        .fetch_one(&admin)
        .await
        .expect("read second line received quantity after rollback");
        assert_eq!(second_line_received, "0.0000");
        assert_eq!(
            idempotency_count(&admin, tenant, multi_warehouse_key).await,
            0
        );
        assert_eq!(
            snapshot(&admin, foreign_tenant_id, &foreign_fixture).await,
            foreign_before
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

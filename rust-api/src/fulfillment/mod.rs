//! Fulfillment: shipment posting and sales/purchase return posting.

use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde::{Deserialize, Serialize};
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
    crate::contract::error_response(s, d)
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
    use crate::test_support::{connect_pools, seed_identity, seed_stock_receipt, send_json};
    use serde_json::json;

    #[test]
    fn fulfillment_quantities_require_positive_fixed_precision_decimals() {
        assert!(qty("1.2500"));
        assert!(!qty("0"));
        assert!(!qty("-1"));
        assert!(!qty("1.00000"));
        assert!(!qty("1e4"));
    }

    #[tokio::test]
    async fn shipments_and_sales_returns_enforce_caps_idempotency_and_tenant_isolation() {
        use axum::{Router, http::Method};
        use sqlx::Row;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "fulfillment-routes",
            &[
                "fulfillment.shipments.create",
                "fulfillment.shipments.read",
                "sales.returns.create",
                "sales.returns.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let order = Uuid::new_v4();
        let order_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Fulfillment warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(format!("WH-{warehouse}"))
        .execute(&admin)
        .await
        .expect("seed warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Widget','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");
        seed_stock_receipt(&admin, tenant, warehouse, item, user, "20").await;
        sqlx::query(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,$3,'Fulfillment customer')",
        )
        .bind(customer)
        .bind(tenant)
        .bind(customer.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed customer");
        sqlx::query(
            "INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','CONFIRMED',$5)",
        )
        .bind(order)
        .bind(tenant)
        .bind(customer)
        .bind(format!("SO-{order}"))
        .bind(user)
        .execute(&admin)
        .await
        .expect("seed confirmed sales order");
        sqlx::query(
            "INSERT INTO sales_order_lines(id,tenant_id,sales_order_id,line_number,item_id,quantity,unit_price)
             VALUES($1,$2,$3,1,$4,10,5)",
        )
        .bind(order_line)
        .bind(tenant)
        .bind(order)
        .bind(item)
        .execute(&admin)
        .await
        .expect("seed sales order line");

        let tenant_b = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        let warehouse_b = Uuid::new_v4();
        let item_b = Uuid::new_v4();
        let customer_b = Uuid::new_v4();
        let order_b = Uuid::new_v4();
        let order_line_b = Uuid::new_v4();
        let shipment_b = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Fulfillment tenant B',$2)")
            .bind(tenant_b)
            .bind(format!("fulfillment-b-{tenant_b}"))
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
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Widget','EA')",
        )
        .bind(item_b)
        .bind(tenant_b)
        .bind(format!("SKU-B-{item_b}"))
        .execute(&admin)
        .await
        .expect("seed tenant B item");
        sqlx::query(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B customer')",
        )
        .bind(customer_b)
        .bind(tenant_b)
        .bind(customer_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B customer");
        sqlx::query(
            "INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','CONFIRMED',$5)",
        )
        .bind(order_b)
        .bind(tenant_b)
        .bind(customer_b)
        .bind(format!("SO-B-{order_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B sales order");
        sqlx::query(
            "INSERT INTO sales_order_lines(id,tenant_id,sales_order_id,line_number,item_id,quantity,unit_price)
             VALUES($1,$2,$3,1,$4,5,5)",
        )
        .bind(order_line_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(item_b)
        .execute(&admin)
        .await
        .expect("seed tenant B sales order line");
        sqlx::query(
            "INSERT INTO sales_shipments(id,tenant_id,sales_order_id,warehouse_id,shipment_number,created_by)
             VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(shipment_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(warehouse_b)
        .bind(format!("FF-SHIP-B-{shipment_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B draft shipment");
        let shipment_b_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO sales_shipment_lines(id,tenant_id,shipment_id,sales_order_line_id,item_id,quantity)
             VALUES($1,$2,$3,$4,$5,5)",
        )
        .bind(shipment_b_line)
        .bind(tenant_b)
        .bind(shipment_b)
        .bind(order_line_b)
        .bind(item_b)
        .execute(&admin)
        .await
        .expect("seed tenant B shipment line");

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        let shipment_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-SHIP-{order}"),
            "lines": [{"sales_order_line_id": order_line, "quantity": "8"}]
        });
        let (status, created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-001"),
            Some(shipment_payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["status"], "DRAFT");
        let shipment = created["id"].as_str().expect("shipment id").to_owned();

        let (replay_status, replayed) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-001"),
            Some(shipment_payload.clone()),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replayed["id"], created["id"]);

        let (duplicate_status, _) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-002"),
            Some(shipment_payload),
        )
        .await;
        assert_eq!(
            duplicate_status,
            StatusCode::CONFLICT,
            "a new key must not bypass the unique shipment number"
        );
        let shipment_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sales_shipments WHERE tenant_id=$1 AND shipment_number=$2",
        )
        .bind(tenant)
        .bind(format!("FF-SHIP-{order}"))
        .fetch_one(&admin)
        .await
        .expect("count created shipments");
        let created_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='shipment.created' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("count shipment creation audits");
        assert_eq!(shipment_count, 1);
        assert_eq!(created_audits, 1);

        let post_uri = format!("/fulfillment/shipments/{shipment}/post");
        let (post_status, posted) = send_json(
            &app,
            Method::POST,
            &post_uri,
            &token,
            Some("ff-ship-post-001"),
            None,
        )
        .await;
        assert_eq!(post_status, StatusCode::OK);
        assert_eq!(posted["status"], "POSTED");
        let (post_replay_status, post_replayed) = send_json(
            &app,
            Method::POST,
            &post_uri,
            &token,
            Some("ff-ship-post-001"),
            None,
        )
        .await;
        assert_eq!(post_replay_status, StatusCode::OK);
        assert_eq!(post_replayed["id"], posted["id"]);
        let post_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='shipment.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("count shipment posting audits");
        assert_eq!(post_audits, 1);
        let balance: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after shipment");
        assert_eq!(balance, "12.0000");

        let second_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-OVER-{}", order.simple()),
            "lines": [{"sales_order_line_id": order_line, "quantity": "3"}]
        });
        let (over_status, over_created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-over-001"),
            Some(second_payload),
        )
        .await;
        assert_eq!(over_status, StatusCode::CREATED);
        let over_shipment = over_created["id"].as_str().expect("over shipment id");
        let (over_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{over_shipment}/post"),
            &token,
            Some("ff-ship-post-over-001"),
            None,
        )
        .await;
        assert_eq!(
            over_post_status,
            StatusCode::CONFLICT,
            "shipment quantity must not exceed remaining confirmed order quantity"
        );
        let balance_after_over: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected shipment");
        assert_eq!(balance_after_over, "12.0000");

        let exact_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-EXACT-{}", order.simple()),
            "lines": [{"sales_order_line_id": order_line, "quantity": "2"}]
        });
        let (exact_status, exact_created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-exact-001"),
            Some(exact_payload),
        )
        .await;
        assert_eq!(exact_status, StatusCode::CREATED);
        let exact_shipment = exact_created["id"].as_str().expect("exact shipment id");
        let (exact_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{exact_shipment}/post"),
            &token,
            Some("ff-ship-post-exact-001"),
            None,
        )
        .await;
        assert_eq!(exact_post_status, StatusCode::OK);
        let balance_after_exact: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after exact shipment");
        assert_eq!(balance_after_exact, "10.0000");

        let shipment_line: Uuid = sqlx::query_scalar(
            "SELECT id FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2::uuid",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("read posted shipment line id");
        let return_payload = json!({
            "source_id": shipment,
            "return_number": format!("SR-{shipment}"),
            "reason": "damaged in transit",
            "lines": [{"source_line_id": shipment_line, "quantity": "5"}]
        });
        let (return_status, created_return) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-001"),
            Some(return_payload.clone()),
        )
        .await;
        assert_eq!(return_status, StatusCode::CREATED);
        let return_id = created_return["id"]
            .as_str()
            .expect("sales return id")
            .to_owned();
        let (return_replay_status, return_replayed) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-001"),
            Some(return_payload),
        )
        .await;
        assert_eq!(return_replay_status, StatusCode::CREATED);
        assert_eq!(return_replayed["id"], created_return["id"]);
        let return_created_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='sales_return.created' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count sales return creation audits");
        assert_eq!(return_created_audits, 1);

        let return_post_uri = format!("/sales/returns/{return_id}/post");
        let (return_post_status, return_posted) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_post_status, StatusCode::OK);
        assert_eq!(return_posted["status"], "POSTED");
        let (return_post_replay_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_post_replay_status, StatusCode::OK);
        let (return_repost_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-new-key-001"),
            None,
        )
        .await;
        assert_eq!(
            return_repost_status,
            StatusCode::CONFLICT,
            "already posted returns reject a new idempotency key"
        );
        let return_post_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='sales_return.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count sales return posting audits");
        assert_eq!(return_post_audits, 1);
        let balance_after_return: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after sales return");
        assert_eq!(balance_after_return, "15.0000");

        let over_return_payload = json!({
            "source_id": shipment,
            "return_number": format!("SR-OVER-{shipment}"),
            "reason": "second return exceeds original quantity",
            "lines": [{"source_line_id": shipment_line, "quantity": "4"}]
        });
        let (over_return_status, over_return) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-over-001"),
            Some(over_return_payload),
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
            &format!("/sales/returns/{over_return_id}/post"),
            &token,
            Some("ff-sr-post-over-001"),
            None,
        )
        .await;
        assert_eq!(
            over_return_post_status,
            StatusCode::CONFLICT,
            "return quantity must not exceed unreturned source quantity"
        );
        let return_state =
            sqlx::query("SELECT status FROM sales_returns WHERE tenant_id=$1 AND id=$2::uuid")
                .bind(tenant)
                .bind(&over_return_id)
                .fetch_one(&admin)
                .await
                .expect("read rejected return state");
        assert_eq!(return_state.get::<String, _>("status"), "DRAFT");
        let balance_after_rejected_return: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected return");
        assert_eq!(balance_after_rejected_return, "15.0000");

        let (list_status, listed) = send_json(
            &app,
            Method::GET,
            "/fulfillment/shipments",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(list_status, StatusCode::OK);
        let listed_items = listed.as_array().expect("shipment list array");
        assert_eq!(listed_items.len(), 3);
        assert!(
            listed_items
                .iter()
                .all(|entry| entry["id"] != json!(shipment_b.to_string())),
            "tenant A must not see tenant B shipments"
        );
        let (foreign_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{shipment_b}/post"),
            &token,
            Some("ff-ship-post-foreign-001"),
            None,
        )
        .await;
        assert_eq!(foreign_post_status, StatusCode::NOT_FOUND);
        let (foreign_create_status, _) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-foreign-001"),
            Some(json!({
                "sales_order_id": order_b,
                "warehouse_id": warehouse,
                "shipment_number": format!("FF-FOREIGN-{}", order.simple()),
                "lines": [{"sales_order_line_id": order_line_b, "quantity": "1"}]
            })),
        )
        .await;
        assert_eq!(foreign_create_status, StatusCode::CONFLICT);
        let (foreign_return_status, _) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-foreign-001"),
            Some(json!({
                "source_id": shipment_b,
                "return_number": format!("SR-FOREIGN-{shipment}"),
                "reason": "foreign source",
                "lines": [{"source_line_id": shipment_b_line, "quantity": "1"}]
            })),
        )
        .await;
        assert_eq!(foreign_return_status, StatusCode::CONFLICT);
        let tenant_b_balances: i64 =
            sqlx::query_scalar("SELECT count(*) FROM stock_balances WHERE tenant_id=$1")
                .bind(tenant_b)
                .fetch_one(&admin)
                .await
                .expect("count tenant B stock balances");
        assert_eq!(tenant_b_balances, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

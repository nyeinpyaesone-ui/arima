use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::test_support::{connect_pools, seed_identity, seed_stock_receipt, send_json};

use super::routes;

fn app(runtime: PgPool) -> Router {
    Router::new()
        .merge(routes())
        .merge(crate::procurement::routes())
        .with_state(AppState {
            database: Some(runtime),
            ..AppState::default()
        })
}

async fn seed_warehouse(admin: &PgPool, tenant: Uuid, active: bool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO warehouses(id,tenant_id,code,name,is_active)
         VALUES($1,$2,$3,'Fulfillment warehouse',$4)",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("WH-{}", id.simple()))
    .bind(active)
    .execute(admin)
    .await
    .expect("seed fulfillment warehouse");
    id
}

async fn seed_item(admin: &PgPool, tenant: Uuid, active: bool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom,is_active)
         VALUES($1,$2,$3,'Widget','EA',$4)",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("SKU-{}", id.simple()))
    .bind(active)
    .execute(admin)
    .await
    .expect("seed fulfillment item");
    id
}

async fn seed_order(
    admin: &PgPool,
    tenant: Uuid,
    customer: Uuid,
    user: Uuid,
    lines: &[(Uuid, &str)],
) -> (Uuid, Vec<Uuid>) {
    let order = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,status,created_by)
         VALUES($1,$2,$3,$4,'USD','CONFIRMED',$5)",
    )
    .bind(order)
    .bind(tenant)
    .bind(customer)
    .bind(format!("SO-{}", order.simple()))
    .bind(user)
    .execute(admin)
    .await
    .expect("seed sales order");
    let mut line_ids = Vec::with_capacity(lines.len());
    for (index, (item, quantity)) in lines.iter().enumerate() {
        let line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO sales_order_lines
             (id,tenant_id,sales_order_id,line_number,item_id,quantity,unit_price)
             VALUES($1,$2,$3,$4,$5,$6::numeric,5)",
        )
        .bind(line)
        .bind(tenant)
        .bind(order)
        .bind(i32::try_from(index + 1).expect("line number fits i32"))
        .bind(*item)
        .bind(*quantity)
        .execute(admin)
        .await
        .expect("seed sales order line");
        line_ids.push(line);
    }
    (order, line_ids)
}

async fn seed_customer(admin: &PgPool, tenant: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,$3,'Customer')")
        .bind(id)
        .bind(tenant)
        .bind(id.simple().to_string())
        .execute(admin)
        .await
        .expect("seed fulfillment customer");
    id
}

async fn stock_reconciles(admin: &PgPool, tenant: Uuid, warehouse: Uuid, item: Uuid) -> String {
    let balance: String = sqlx::query_scalar(
        "SELECT COALESCE(MAX(quantity_on_hand),0)::text FROM stock_balances
         WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
    )
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .fetch_one(admin)
    .await
    .expect("read stock balance");
    let ledger: String = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE WHEN direction='IN' THEN quantity ELSE -quantity END),0)::text
         FROM stock_movements
         WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
    )
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .fetch_one(admin)
    .await
    .expect("read stock ledger");
    assert_eq!(balance, ledger, "stock balance must reconcile to ledger");
    balance
}

async fn create_shipment(
    app: &Router,
    token: &str,
    key: &str,
    order: Uuid,
    warehouse: Uuid,
    lines: Vec<Value>,
) -> (StatusCode, Value) {
    send_json(
        app,
        Method::POST,
        "/fulfillment/shipments",
        token,
        Some(key),
        Some(json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("SHIP-{}", Uuid::new_v4().simple()),
            "lines": lines
        })),
    )
    .await
}

#[tokio::test]
async fn concurrent_shipment_posts_cannot_exceed_order_remaining_quantity() {
    let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
    let (admin, runtime) = connect_pools().await;
    let identity = seed_identity(
        &admin,
        "fulfillment-concurrent-order",
        &["fulfillment.shipments.create", "fulfillment.shipments.read"],
    )
    .await;
    let tenant = identity.tenant;
    let user = identity.user;
    let token = identity.token.clone();
    let warehouse = seed_warehouse(&admin, tenant, true).await;
    let item = seed_item(&admin, tenant, true).await;
    let customer = seed_customer(&admin, tenant).await;
    seed_stock_receipt(&admin, tenant, warehouse, item, user, "20").await;
    let (order, line_ids) = seed_order(&admin, tenant, customer, user, &[(item, "10")]).await;
    let app = app(runtime.clone());

    let (status_a, created_a) = create_shipment(
        &app,
        &token,
        "ff-conc-a-create",
        order,
        warehouse,
        vec![json!({"sales_order_line_id": line_ids[0], "quantity": "6"})],
    )
    .await;
    assert_eq!(status_a, StatusCode::CREATED);
    let shipment_a = created_a["id"].as_str().expect("shipment a id").to_owned();

    let (status_b, created_b) = create_shipment(
        &app,
        &token,
        "ff-conc-b-create",
        order,
        warehouse,
        vec![json!({"sales_order_line_id": line_ids[0], "quantity": "6"})],
    )
    .await;
    assert_eq!(status_b, StatusCode::CREATED);
    let shipment_b = created_b["id"].as_str().expect("shipment b id").to_owned();

    let first = {
        let app = app.clone();
        let token = token.clone();
        let shipment = shipment_a.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/fulfillment/shipments/{shipment}/post"),
                &token,
                Some("ff-conc-a-post"),
                None,
            )
            .await
        })
    };
    let second = {
        let app = app.clone();
        let token = token.clone();
        let shipment = shipment_b.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/fulfillment/shipments/{shipment}/post"),
                &token,
                Some("ff-conc-b-post"),
                None,
            )
            .await
        })
    };
    let (result_a, result_b) = tokio::join!(first, second);
    let statuses = [
        result_a.expect("join post a").0,
        result_b.expect("join post b").0,
    ];
    assert_eq!(
        statuses.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "exactly one shipment post may consume the remaining order quantity: {statuses:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::CONFLICT)
            .count(),
        1,
        "the competing shipment must be rejected: {statuses:?}"
    );
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "14.0000"
    );
    let posted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sales_shipments
         WHERE tenant_id=$1 AND id = ANY($2::uuid[]) AND status='POSTED'",
    )
    .bind(tenant)
    .bind(vec![
        Uuid::parse_str(&shipment_a).expect("shipment a uuid"),
        Uuid::parse_str(&shipment_b).expect("shipment b uuid"),
    ])
    .fetch_one(&admin)
    .await
    .expect("count posted shipments");
    assert_eq!(posted, 1);
    let movements: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements
         WHERE tenant_id=$1 AND source_type='SALES_SHIPMENT' AND source_id = ANY($2::text[])",
    )
    .bind(tenant)
    .bind(vec![shipment_a.clone(), shipment_b.clone()])
    .fetch_one(&admin)
    .await
    .expect("count shipment movements");
    assert_eq!(movements, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE tenant_id=$1 AND action='shipment.posted' AND entity_id = ANY($2::text[])",
    )
    .bind(tenant)
    .bind(vec![shipment_a, shipment_b])
    .fetch_one(&admin)
    .await
    .expect("count shipment post audits");
    assert_eq!(audits, 1);

    identity.finish().await;
    admin.close().await;
    runtime.close().await;
}

#[tokio::test]
async fn concurrent_shipment_posts_cannot_oversell_shared_stock() {
    let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
    let (admin, runtime) = connect_pools().await;
    let identity = seed_identity(
        &admin,
        "fulfillment-concurrent-stock",
        &["fulfillment.shipments.create", "fulfillment.shipments.read"],
    )
    .await;
    let tenant = identity.tenant;
    let user = identity.user;
    let token = identity.token.clone();
    let warehouse = seed_warehouse(&admin, tenant, true).await;
    let item = seed_item(&admin, tenant, true).await;
    let customer_a = seed_customer(&admin, tenant).await;
    let customer_b = seed_customer(&admin, tenant).await;
    seed_stock_receipt(&admin, tenant, warehouse, item, user, "10").await;
    let (order_a, line_a) = seed_order(&admin, tenant, customer_a, user, &[(item, "8")]).await;
    let (order_b, line_b) = seed_order(&admin, tenant, customer_b, user, &[(item, "8")]).await;
    let app = app(runtime.clone());

    let (status_a, created_a) = create_shipment(
        &app,
        &token,
        "ff-stock-a-create",
        order_a,
        warehouse,
        vec![json!({"sales_order_line_id": line_a[0], "quantity": "8"})],
    )
    .await;
    assert_eq!(status_a, StatusCode::CREATED);
    let shipment_a = created_a["id"].as_str().expect("shipment a id").to_owned();
    let (status_b, created_b) = create_shipment(
        &app,
        &token,
        "ff-stock-b-create",
        order_b,
        warehouse,
        vec![json!({"sales_order_line_id": line_b[0], "quantity": "8"})],
    )
    .await;
    assert_eq!(status_b, StatusCode::CREATED);
    let shipment_b = created_b["id"].as_str().expect("shipment b id").to_owned();

    let first = {
        let app = app.clone();
        let token = token.clone();
        let shipment = shipment_a.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/fulfillment/shipments/{shipment}/post"),
                &token,
                Some("ff-stock-a-post"),
                None,
            )
            .await
        })
    };
    let second = {
        let app = app.clone();
        let token = token.clone();
        let shipment = shipment_b.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/fulfillment/shipments/{shipment}/post"),
                &token,
                Some("ff-stock-b-post"),
                None,
            )
            .await
        })
    };
    let (result_a, result_b) = tokio::join!(first, second);
    let statuses = [
        result_a.expect("join post a").0,
        result_b.expect("join post b").0,
    ];
    assert_eq!(
        statuses.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "only one 8-unit shipment may draw from 10 units of stock: {statuses:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::CONFLICT)
            .count(),
        1,
        "the oversell attempt must fail: {statuses:?}"
    );
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "2.0000"
    );
    let posted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sales_shipments
         WHERE tenant_id=$1 AND id = ANY($2::uuid[]) AND status='POSTED'",
    )
    .bind(tenant)
    .bind(vec![
        Uuid::parse_str(&shipment_a).expect("shipment a uuid"),
        Uuid::parse_str(&shipment_b).expect("shipment b uuid"),
    ])
    .fetch_one(&admin)
    .await
    .expect("count posted shipments");
    assert_eq!(posted, 1);

    identity.finish().await;
    admin.close().await;
    runtime.close().await;
}

#[tokio::test]
async fn shipment_post_rolls_back_partial_stock_writes_on_failure() {
    let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
    let (admin, runtime) = connect_pools().await;
    let identity = seed_identity(
        &admin,
        "fulfillment-ship-rollback",
        &["fulfillment.shipments.create", "fulfillment.shipments.read"],
    )
    .await;
    let tenant = identity.tenant;
    let user = identity.user;
    let token = identity.token.clone();
    let warehouse = seed_warehouse(&admin, tenant, true).await;
    let item = seed_item(&admin, tenant, true).await;
    let customer = seed_customer(&admin, tenant).await;
    seed_stock_receipt(&admin, tenant, warehouse, item, user, "6").await;
    // Each line fits the order independently (10 ordered), but 4 + 4 > 6 on hand.
    // The first processed line always writes a stock movement before the second fails.
    let (order, line_ids) = seed_order(
        &admin,
        tenant,
        customer,
        user,
        &[(item, "10"), (item, "10")],
    )
    .await;
    let app = app(runtime.clone());
    let (create_status, created) = create_shipment(
        &app,
        &token,
        "ff-rollback-create",
        order,
        warehouse,
        vec![
            json!({"sales_order_line_id": line_ids[0], "quantity": "4"}),
            json!({"sales_order_line_id": line_ids[1], "quantity": "4"}),
        ],
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED);
    let shipment = created["id"].as_str().expect("shipment id").to_owned();

    let (post_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/fulfillment/shipments/{shipment}/post"),
        &token,
        Some("ff-rollback-post"),
        None,
    )
    .await;
    assert_eq!(post_status, StatusCode::CONFLICT);

    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "6.0000",
        "failed shipment post must roll back the partial issue movement"
    );
    let shipment_status: String =
        sqlx::query_scalar("SELECT status FROM sales_shipments WHERE tenant_id=$1 AND id=$2")
            .bind(tenant)
            .bind(Uuid::parse_str(&shipment).expect("shipment uuid"))
            .fetch_one(&admin)
            .await
            .expect("read shipment status after rollback");
    assert_eq!(shipment_status, "DRAFT");
    let movements: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements
         WHERE tenant_id=$1 AND source_type='SALES_SHIPMENT' AND source_id=$2",
    )
    .bind(tenant)
    .bind(&shipment)
    .fetch_one(&admin)
    .await
    .expect("count shipment movements after rollback");
    assert_eq!(movements, 0);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE tenant_id=$1 AND action='shipment.posted' AND entity_id=$2",
    )
    .bind(tenant)
    .bind(&shipment)
    .fetch_one(&admin)
    .await
    .expect("count shipment post audits after rollback");
    assert_eq!(audits, 0);
    let idempotency: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM idempotency_keys
         WHERE tenant_id=$1 AND key='ff-rollback-post' AND response_status IS NOT NULL",
    )
    .bind(tenant)
    .fetch_one(&admin)
    .await
    .expect("count idempotency records after rollback");
    assert_eq!(idempotency, 0);

    let (inactive_status, _) = create_shipment(
        &app,
        &token,
        "ff-inactive-wh-create",
        order,
        seed_warehouse(&admin, tenant, false).await,
        vec![json!({"sales_order_line_id": line_ids[0], "quantity": "1"})],
    )
    .await;
    assert_eq!(inactive_status, StatusCode::CONFLICT);
    let (missing_key_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/fulfillment/shipments/{shipment}/post"),
        &token,
        None,
        None,
    )
    .await;
    assert_eq!(missing_key_status, StatusCode::BAD_REQUEST);

    identity.finish().await;
    admin.close().await;
    runtime.close().await;
}

#[tokio::test]
async fn purchase_return_lifecycle_enforces_remaining_quantity_and_idempotency() {
    let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
    let (admin, runtime) = connect_pools().await;
    let identity = seed_identity(
        &admin,
        "fulfillment-purchase-return",
        &[
            "procurement.goods_receipts.post",
            "procurement.returns.create",
            "procurement.returns.read",
        ],
    )
    .await;
    let tenant = identity.tenant;
    let user = identity.user;
    let token = identity.token.clone();
    let warehouse = seed_warehouse(&admin, tenant, true).await;
    let item = seed_item(&admin, tenant, true).await;
    let supplier = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO suppliers(id,tenant_id,code,name,is_active) VALUES($1,$2,$3,'Supplier',true)",
    )
    .bind(supplier)
    .bind(tenant)
    .bind(format!("SUP-{}", supplier.simple()))
    .execute(&admin)
    .await
    .expect("seed purchase return supplier");
    let purchase_order = Uuid::new_v4();
    let purchase_line = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO purchase_orders
         (id,tenant_id,supplier_id,order_number,currency,status,created_by)
         VALUES($1,$2,$3,$4,'USD','APPROVED',$5)",
    )
    .bind(purchase_order)
    .bind(tenant)
    .bind(supplier)
    .bind(format!("PO-{}", purchase_order.simple()))
    .bind(user)
    .execute(&admin)
    .await
    .expect("seed purchase order");
    sqlx::query(
        "INSERT INTO purchase_order_lines
         (id,tenant_id,purchase_order_id,line_number,item_id,quantity_ordered,unit_price)
         VALUES($1,$2,$3,1,$4,10,2)",
    )
    .bind(purchase_line)
    .bind(tenant)
    .bind(purchase_order)
    .bind(item)
    .execute(&admin)
    .await
    .expect("seed purchase order line");
    let app = app(runtime.clone());

    let (receipt_status, receipt) = send_json(
        &app,
        Method::POST,
        "/procurement/goods-receipts",
        &token,
        Some("pr-gr-create"),
        Some(json!({
            "purchase_order_id": purchase_order,
            "receipt_number": format!("GR-{}", purchase_order.simple()),
            "lines": [{
                "purchase_order_line_id": purchase_line,
                "warehouse_id": warehouse,
                "quantity": "10"
            }]
        })),
    )
    .await;
    assert_eq!(receipt_status, StatusCode::CREATED);
    let receipt_id = receipt["id"].as_str().expect("goods receipt id").to_owned();
    let receipt_line: Uuid = sqlx::query_scalar(
        "SELECT id FROM goods_receipt_lines WHERE tenant_id=$1 AND goods_receipt_id=$2",
    )
    .bind(tenant)
    .bind(Uuid::parse_str(&receipt_id).expect("receipt uuid"))
    .fetch_one(&admin)
    .await
    .expect("read goods receipt line");
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "10.0000"
    );

    let create_body = |quantity: &str| {
        json!({
            "source_id": receipt_id,
            "return_number": format!("PR-{}", Uuid::new_v4().simple()),
            "reason": "damaged on receipt",
            "lines": [{"source_line_id": receipt_line, "quantity": quantity}]
        })
    };
    let first_request = create_body("4");
    let (create_status, created) = send_json(
        &app,
        Method::POST,
        "/procurement/returns",
        &token,
        Some("pr-create-001"),
        Some(first_request.clone()),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED);
    assert_eq!(created["status"], "DRAFT");
    let return_id = created["id"]
        .as_str()
        .expect("purchase return id")
        .to_owned();
    let (replay_status, replayed) = send_json(
        &app,
        Method::POST,
        "/procurement/returns",
        &token,
        Some("pr-create-001"),
        Some(first_request),
    )
    .await;
    assert_eq!(replay_status, StatusCode::CREATED);
    assert_eq!(replayed["id"], created["id"]);
    let (conflict_status, _) = send_json(
        &app,
        Method::POST,
        "/procurement/returns",
        &token,
        Some("pr-create-001"),
        Some(create_body("5")),
    )
    .await;
    assert_eq!(conflict_status, StatusCode::CONFLICT);

    let (post_status, posted) = send_json(
        &app,
        Method::POST,
        &format!("/procurement/returns/{return_id}/post"),
        &token,
        Some("pr-post-001"),
        None,
    )
    .await;
    assert_eq!(post_status, StatusCode::OK);
    assert_eq!(posted["status"], "POSTED");
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "6.0000"
    );
    let (post_replay_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/procurement/returns/{return_id}/post"),
        &token,
        Some("pr-post-001"),
        None,
    )
    .await;
    assert_eq!(post_replay_status, StatusCode::OK);
    let (repost_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/procurement/returns/{return_id}/post"),
        &token,
        Some("pr-post-new-key"),
        None,
    )
    .await;
    assert_eq!(repost_status, StatusCode::CONFLICT);
    let movement_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements
         WHERE tenant_id=$1 AND source_type='PURCHASE_RETURN' AND source_id=$2",
    )
    .bind(tenant)
    .bind(&return_id)
    .fetch_one(&admin)
    .await
    .expect("count purchase return movements");
    assert_eq!(movement_rows, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE tenant_id=$1 AND action='purchase_return.posted' AND entity_id=$2",
    )
    .bind(tenant)
    .bind(&return_id)
    .fetch_one(&admin)
    .await
    .expect("count purchase return audits");
    assert_eq!(audits, 1);

    let (second_create_status, second_created) = send_json(
        &app,
        Method::POST,
        "/procurement/returns",
        &token,
        Some("pr-create-over"),
        Some(create_body("7")),
    )
    .await;
    assert_eq!(second_create_status, StatusCode::CREATED);
    let second_id = second_created["id"]
        .as_str()
        .expect("second purchase return id")
        .to_owned();
    let (second_post_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/procurement/returns/{second_id}/post"),
        &token,
        Some("pr-post-over"),
        None,
    )
    .await;
    assert_eq!(second_post_status, StatusCode::CONFLICT);
    let second_state: String =
        sqlx::query_scalar("SELECT status FROM purchase_returns WHERE tenant_id=$1 AND id=$2")
            .bind(tenant)
            .bind(Uuid::parse_str(&second_id).expect("second return uuid"))
            .fetch_one(&admin)
            .await
            .expect("read rejected purchase return state");
    assert_eq!(second_state, "DRAFT");
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "6.0000"
    );

    identity.finish().await;
    admin.close().await;
    runtime.close().await;
}

#[tokio::test]
async fn concurrent_sales_return_posts_cannot_exceed_unreturned_quantity() {
    let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
    let (admin, runtime) = connect_pools().await;
    let identity = seed_identity(
        &admin,
        "fulfillment-concurrent-return",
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
    let warehouse = seed_warehouse(&admin, tenant, true).await;
    let item = seed_item(&admin, tenant, true).await;
    let customer = seed_customer(&admin, tenant).await;
    seed_stock_receipt(&admin, tenant, warehouse, item, user, "20").await;
    let (order, line_ids) = seed_order(&admin, tenant, customer, user, &[(item, "5")]).await;
    let app = app(runtime.clone());

    let (shipment_status, shipment_body) = create_shipment(
        &app,
        &token,
        "ff-sr-ship-create",
        order,
        warehouse,
        vec![json!({"sales_order_line_id": line_ids[0], "quantity": "5"})],
    )
    .await;
    assert_eq!(shipment_status, StatusCode::CREATED);
    let shipment_id = shipment_body["id"]
        .as_str()
        .expect("shipment id")
        .to_owned();
    let (post_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/fulfillment/shipments/{shipment_id}/post"),
        &token,
        Some("ff-sr-ship-post"),
        None,
    )
    .await;
    assert_eq!(post_status, StatusCode::OK);
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "15.0000"
    );
    let shipment_line: Uuid = sqlx::query_scalar(
        "SELECT id FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2",
    )
    .bind(tenant)
    .bind(Uuid::parse_str(&shipment_id).expect("shipment uuid"))
    .fetch_one(&admin)
    .await
    .expect("read shipment line");

    let create_return = |key: &str, number: String| {
        let app = app.clone();
        let token = token.clone();
        let shipment_id = shipment_id.clone();
        let key = key.to_owned();
        async move {
            send_json(
                &app,
                Method::POST,
                "/sales/returns",
                &token,
                Some(&key),
                Some(json!({
                    "source_id": shipment_id,
                    "return_number": number,
                    "reason": "concurrent return",
                    "lines": [{"source_line_id": shipment_line, "quantity": "4"}]
                })),
            )
            .await
        }
    };
    let (create_a_status, create_a) = create_return(
        "ff-sr-conc-a-create",
        format!("SR-A-{}", Uuid::new_v4().simple()),
    )
    .await;
    assert_eq!(create_a_status, StatusCode::CREATED);
    let return_a = create_a["id"].as_str().expect("return a id").to_owned();
    let (create_b_status, create_b) = create_return(
        "ff-sr-conc-b-create",
        format!("SR-B-{}", Uuid::new_v4().simple()),
    )
    .await;
    assert_eq!(create_b_status, StatusCode::CREATED);
    let return_b = create_b["id"].as_str().expect("return b id").to_owned();

    let first = {
        let app = app.clone();
        let token = token.clone();
        let return_id = return_a.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/sales/returns/{return_id}/post"),
                &token,
                Some("ff-sr-conc-a-post"),
                None,
            )
            .await
        })
    };
    let second = {
        let app = app.clone();
        let token = token.clone();
        let return_id = return_b.clone();
        tokio::spawn(async move {
            send_json(
                &app,
                Method::POST,
                &format!("/sales/returns/{return_id}/post"),
                &token,
                Some("ff-sr-conc-b-post"),
                None,
            )
            .await
        })
    };
    let (result_a, result_b) = tokio::join!(first, second);
    let statuses = [
        result_a.expect("join return a").0,
        result_b.expect("join return b").0,
    ];
    assert_eq!(
        statuses.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "only one 4-unit return may fit within the 5 shipped units: {statuses:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::CONFLICT)
            .count(),
        1,
        "the competing return must be rejected: {statuses:?}"
    );
    assert_eq!(
        stock_reconciles(&admin, tenant, warehouse, item).await,
        "19.0000"
    );
    let posted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sales_returns
         WHERE tenant_id=$1 AND id = ANY($2::uuid[]) AND status='POSTED'",
    )
    .bind(tenant)
    .bind(vec![
        Uuid::parse_str(&return_a).expect("return a uuid"),
        Uuid::parse_str(&return_b).expect("return b uuid"),
    ])
    .fetch_one(&admin)
    .await
    .expect("count posted sales returns");
    assert_eq!(posted, 1);
    let movements: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements
         WHERE tenant_id=$1 AND source_type='SALES_RETURN' AND source_id = ANY($2::text[])",
    )
    .bind(tenant)
    .bind(vec![return_a.clone(), return_b.clone()])
    .fetch_one(&admin)
    .await
    .expect("count sales return movements");
    assert_eq!(movements, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE tenant_id=$1 AND action='sales_return.posted' AND entity_id = ANY($2::text[])",
    )
    .bind(tenant)
    .bind(vec![return_a, return_b])
    .fetch_one(&admin)
    .await
    .expect("count sales return post audits");
    assert_eq!(audits, 1);

    identity.finish().await;
    admin.close().await;
    runtime.close().await;
}

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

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
    (status, crate::contract::error_json(status, detail))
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
            get(list_suppliers).post(create_supplier),
        )
        .route(
            "/procurement/purchase-orders",
            get(list_purchase_orders).post(create_purchase_order),
        )
        .route("/procurement/purchase-orders/{id}", get(get_purchase_order))
        .route(
            "/procurement/purchase-orders/{id}/approve",
            post(approve_purchase_order),
        )
        .route(
            "/procurement/goods-receipts",
            get(list_goods_receipts).post(post_goods_receipt),
        )
}

async fn list_suppliers(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal = match domain::authorize(&headers, &pool, "procurement.suppliers.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.suppliers.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let rows = sqlx::query("SELECT id,code,name,email,tax_identifier,is_active FROM suppliers WHERE tenant_id=$1 ORDER BY code LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|row| json!({
            "id": row.get::<Uuid,_>("id"), "code": row.get::<String,_>("code"),
            "name": row.get::<String,_>("name"), "email": row.get::<Option<String>,_>("email"),
            "tax_identifier": row.get::<Option<String>,_>("tax_identifier"),
            "is_active": row.get::<bool,_>("is_active")
        })).collect())).into_response(),
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

async fn create_supplier(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<SupplierInput>,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal = match domain::authorize(&headers, &pool, "procurement.suppliers.create").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "Idempotency-Key required").into_response(),
    };
    let code_length = input.code.trim().chars().count();
    if code_length == 0 || code_length > 40 {
        return error(
            StatusCode::BAD_REQUEST,
            "supplier code must be 1..=40 characters",
        )
        .into_response();
    }
    let name_length = input.name.trim().chars().count();
    if name_length == 0 || name_length > 180 {
        return error(
            StatusCode::BAD_REQUEST,
            "supplier name must be 1..=180 characters",
        )
        .into_response();
    }
    if input
        .tax_identifier
        .as_ref()
        .is_some_and(|value| value.chars().count() > 80)
    {
        return error(
            StatusCode::BAD_REQUEST,
            "supplier tax identifier must be at most 80 characters",
        )
        .into_response();
    }
    let request = json!({"code":input.code,"name":input.name,"email":input.email,"tax_identifier":input.tax_identifier});
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.suppliers.create").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return error(status, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        unreachable!()
    };
    let id = Uuid::new_v4();
    let result = sqlx::query("INSERT INTO suppliers(id,tenant_id,code,name,email,tax_identifier) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(principal.tenant_id).bind(input.code.trim()).bind(input.name.trim())
        .bind(input.email.as_deref()).bind(input.tax_identifier.as_deref()).execute(&mut *tx).await;
    if result.is_err() {
        return error(
            StatusCode::CONFLICT,
            "supplier code already exists or data is invalid",
        )
        .into_response();
    }
    let response = json!({"id":id,"code":input.code,"name":input.name,"is_active":true});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier.created",
        "supplier",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, response.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn create_purchase_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<PurchaseOrderInput>,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.purchase_orders.create").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "Idempotency-Key required").into_response(),
    };
    if input.order_number.trim().is_empty()
        || input.order_number.trim().chars().count() > 48
        || input.lines.is_empty()
        || input.lines.len() > 500
        || input.lines.iter().any(|line| {
            line.description
                .as_ref()
                .is_some_and(|value| value.chars().count() > 255)
        })
    {
        return error(
            StatusCode::BAD_REQUEST,
            "order number and 1..=500 lines are required",
        )
        .into_response();
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid request").into_response(),
    };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.purchase_orders.create").await
    {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return error(status, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        unreachable!()
    };
    let supplier_active = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM suppliers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.supplier_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(supplier_active, Ok(Some(true))) {
        return error(
            StatusCode::CONFLICT,
            "active supplier not found in this tenant",
        )
        .into_response();
    }
    let order_id = Uuid::new_v4();
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    let inserted = sqlx::query("INSERT INTO purchase_orders(id,tenant_id,supplier_id,order_number,currency,created_by) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(order_id).bind(principal.tenant_id).bind(input.supplier_id)
        .bind(input.order_number.trim()).bind(&currency).bind(principal.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return error(
            StatusCode::CONFLICT,
            "purchase order number or header is invalid",
        )
        .into_response();
    }
    let mut line_ids = Vec::with_capacity(input.lines.len());
    for (index, line) in input.lines.iter().enumerate() {
        let line_id = Uuid::new_v4();
        let result = sqlx::query("INSERT INTO purchase_order_lines(id,tenant_id,purchase_order_id,line_number,item_id,description,quantity_ordered,unit_price) SELECT $1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric WHERE EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$5 AND is_active)")
            .bind(line_id).bind(principal.tenant_id).bind(order_id).bind((index + 1) as i32)
            .bind(line.item_id).bind(line.description.as_deref().unwrap_or(""))
            .bind(&line.quantity).bind(&line.unit_price).execute(&mut *tx).await;
        if !matches!(result, Ok(ref query_result) if query_result.rows_affected() == 1) {
            return error(
                StatusCode::CONFLICT,
                "purchase order line has invalid item, quantity or unit price",
            )
            .into_response();
        }
        line_ids.push(line_id);
    }
    let response = json!({"id":order_id,"order_number":input.order_number,"supplier_id":input.supplier_id,"currency":currency,"status":"DRAFT","line_ids":line_ids});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "purchase_order.created",
        "purchase_order",
        order_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, response.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn list_purchase_orders(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.purchase_orders.read").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.purchase_orders.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let rows = sqlx::query("SELECT id,order_number,supplier_id,currency,status,created_at::text FROM purchase_orders WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|row| json!({
            "id":row.get::<Uuid,_>("id"), "order_number":row.get::<String,_>("order_number"),
            "supplier_id":row.get::<Uuid,_>("supplier_id"), "currency":row.get::<String,_>("currency"),
            "status":row.get::<String,_>("status"), "created_at":row.get::<String,_>("created_at")
        })).collect())).into_response(),
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

async fn get_purchase_order(
    Path(order_id): Path<Uuid>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.purchase_orders.read").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.purchase_orders.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let order = sqlx::query(
        "SELECT id,order_number,supplier_id,currency,status,created_at::text
         FROM purchase_orders WHERE tenant_id=$1 AND id=$2",
    )
    .bind(principal.tenant_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await;
    let order = match order {
        Ok(Some(value)) => value,
        Ok(None) => {
            return error(StatusCode::NOT_FOUND, "purchase order not found").into_response();
        }
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    let lines = sqlx::query(
        "SELECT id,line_number,item_id,COALESCE(description,'') AS description,
                quantity_ordered::text,quantity_received::text,unit_price::text
         FROM purchase_order_lines
         WHERE tenant_id=$1 AND purchase_order_id=$2
         ORDER BY line_number",
    )
    .bind(principal.tenant_id)
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await;
    let lines = match lines {
        Ok(rows) => rows,
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    Json(json!({
        "id": order.get::<Uuid, _>("id"),
        "order_number": order.get::<String, _>("order_number"),
        "supplier_id": order.get::<Uuid, _>("supplier_id"),
        "currency": order.get::<String, _>("currency"),
        "status": order.get::<String, _>("status"),
        "created_at": order.get::<String, _>("created_at"),
        "lines": lines.iter().map(|line| json!({
            "id": line.get::<Uuid, _>("id"),
            "line_number": line.get::<i32, _>("line_number"),
            "item_id": line.get::<Uuid, _>("item_id"),
            "description": line.get::<String, _>("description"),
            "quantity_ordered": line.get::<String, _>("quantity_ordered"),
            "quantity_received": line.get::<String, _>("quantity_received"),
            "unit_price": line.get::<String, _>("unit_price")
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

async fn approve_purchase_order(
    Path(order_id): Path<Uuid>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.purchase_orders.approve").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "Idempotency-Key required").into_response(),
    };
    let request = json!({"purchase_order_id":order_id,"action":"approve"});
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.purchase_orders.approve").await
    {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return error(status, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        unreachable!()
    };
    let row = sqlx::query("UPDATE purchase_orders SET status='APPROVED',approved_by=$3,approved_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT' AND EXISTS (SELECT 1 FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2) RETURNING id,order_number")
        .bind(principal.tenant_id).bind(order_id).bind(principal.user_id).fetch_optional(&mut *tx).await;
    let row = match row {
        Ok(Some(value)) => value,
        Ok(None) => {
            return error(
                StatusCode::CONFLICT,
                "draft purchase order with lines not found",
            )
            .into_response();
        }
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    let response = json!({"id":row.get::<Uuid,_>("id"),"order_number":row.get::<String,_>("order_number"),"status":"APPROVED"});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "purchase_order.approved",
        "purchase_order",
        order_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 200, response.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    }
    Json(response).into_response()
}

async fn post_goods_receipt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<GoodsReceiptInput>,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.goods_receipts.post").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "Idempotency-Key required").into_response(),
    };
    if input.receipt_number.trim().is_empty()
        || input.receipt_number.trim().chars().count() > 48
        || input.lines.is_empty()
        || input.lines.len() > 500
    {
        return error(
            StatusCode::BAD_REQUEST,
            "receipt number and 1..=500 lines are required",
        )
        .into_response();
    }
    let mut unique_lines = HashSet::new();
    if input
        .lines
        .iter()
        .any(|line| !unique_lines.insert(line.purchase_order_line_id))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "a purchase order line may appear only once per receipt",
        )
        .into_response();
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid request").into_response(),
    };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.goods_receipts.post").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return error(status, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        unreachable!()
    };
    let order =
        sqlx::query("SELECT status FROM purchase_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(principal.tenant_id)
            .bind(input.purchase_order_id)
            .fetch_optional(&mut *tx)
            .await;
    let order_status = match order {
        Ok(Some(row)) => row.get::<String, _>("status"),
        Ok(None) => {
            return error(StatusCode::NOT_FOUND, "purchase order not found").into_response();
        }
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    if order_status != "APPROVED" && order_status != "PARTIALLY_RECEIVED" {
        return error(
            StatusCode::CONFLICT,
            "only approved purchase orders can receive goods",
        )
        .into_response();
    }
    let receipt_id = Uuid::new_v4();
    if sqlx::query("INSERT INTO goods_receipts(id,tenant_id,purchase_order_id,receipt_number,received_by) VALUES($1,$2,$3,$4,$5)")
        .bind(receipt_id).bind(principal.tenant_id).bind(input.purchase_order_id)
        .bind(input.receipt_number.trim()).bind(principal.user_id).execute(&mut *tx).await.is_err() {
        return error(StatusCode::CONFLICT, "receipt number already exists or receipt is invalid").into_response();
    }
    for line in &input.lines {
        let po_line = sqlx::query("SELECT item_id,quantity_ordered::text,quantity_received::text FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3 FOR UPDATE")
            .bind(principal.tenant_id).bind(input.purchase_order_id).bind(line.purchase_order_line_id)
            .fetch_optional(&mut *tx).await;
        let po_line = match po_line {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error(StatusCode::NOT_FOUND, "purchase order line not found")
                    .into_response();
            }
            Err(_) => {
                return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                    .into_response();
            }
        };
        let item_id: Uuid = po_line.get("item_id");
        let received: String = po_line.get("quantity_received");
        let remaining = sqlx::query_scalar::<_, bool>(
            "SELECT $1::numeric > 0 AND $1::numeric <= $2::numeric - $3::numeric",
        )
        .bind(&line.quantity)
        .bind(po_line.get::<String, _>("quantity_ordered"))
        .bind(&received)
        .fetch_one(&mut *tx)
        .await;
        if !matches!(remaining, Ok(true)) {
            return error(StatusCode::CONFLICT, "receipt quantity must be positive and cannot exceed the remaining ordered quantity").into_response();
        }
        let movement_id = Uuid::new_v4();
        if sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) SELECT $1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'PROCUREMENT_RECEIPT',$6,$7 WHERE EXISTS (SELECT 1 FROM warehouses WHERE tenant_id=$2 AND id=$3 AND is_active) AND EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$4 AND is_active)")
            .bind(movement_id).bind(principal.tenant_id).bind(line.warehouse_id).bind(item_id)
            .bind(&line.quantity).bind(receipt_id.to_string()).bind(principal.user_id)
            .execute(&mut *tx).await.is_err() {
            return error(StatusCode::CONFLICT, "stock receipt rejected; verify active warehouse, item and quantity").into_response();
        }
        if sqlx::query("UPDATE purchase_order_lines SET quantity_received=quantity_received+$4::numeric WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3")
            .bind(principal.tenant_id).bind(input.purchase_order_id).bind(line.purchase_order_line_id)
            .bind(&line.quantity).execute(&mut *tx).await.is_err() {
            return error(StatusCode::CONFLICT, "purchase order receipt quantity update failed").into_response();
        }
        if sqlx::query("INSERT INTO goods_receipt_lines(id,tenant_id,goods_receipt_id,purchase_order_line_id,warehouse_id,item_id,quantity,stock_movement_id) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8)")
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(receipt_id).bind(line.purchase_order_line_id)
            .bind(line.warehouse_id).bind(item_id).bind(&line.quantity).bind(movement_id)
            .execute(&mut *tx).await.is_err() {
            return error(StatusCode::CONFLICT, "goods receipt line rejected").into_response();
        }
    }
    let updated = sqlx::query("UPDATE purchase_orders po SET status=CASE WHEN EXISTS (SELECT 1 FROM purchase_order_lines pol WHERE pol.tenant_id=po.tenant_id AND pol.purchase_order_id=po.id AND pol.quantity_received < pol.quantity_ordered) THEN 'PARTIALLY_RECEIVED' ELSE 'RECEIVED' END WHERE po.tenant_id=$1 AND po.id=$2 RETURNING status")
        .bind(principal.tenant_id).bind(input.purchase_order_id).fetch_one(&mut *tx).await;
    let status: String = match updated {
        Ok(row) => row.get("status"),
        Err(_) => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "purchase order status update failed",
            )
            .into_response();
        }
    };
    let response = json!({"id":receipt_id,"receipt_number":input.receipt_number,"purchase_order_id":input.purchase_order_id,"status":"POSTED","purchase_order_status":status});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "goods_receipt.posted",
        "goods_receipt",
        receipt_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, response.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn list_goods_receipts(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.goods_receipts.read").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.goods_receipts.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let rows = sqlx::query("SELECT gr.id,gr.receipt_number,gr.purchase_order_id,gr.status,gr.received_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',gl.id,'item_id',gl.item_id,'quantity',gl.quantity::text,'warehouse_id',gl.warehouse_id) ORDER BY gl.id) FROM goods_receipt_lines gl WHERE gl.tenant_id=gr.tenant_id AND gl.goods_receipt_id=gr.id),'[]'::jsonb) AS lines FROM goods_receipts gr WHERE gr.tenant_id=$1 ORDER BY gr.received_at DESC LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|row| json!({
            "id":row.get::<Uuid,_>("id"), "receipt_number":row.get::<String,_>("receipt_number"),
            "purchase_order_id":row.get::<Uuid,_>("purchase_order_id"), "status":row.get::<String,_>("status"),
            "received_at":row.get::<String,_>("received_at"), "lines":row.get::<Value,_>("lines")
        })).collect())).into_response(),
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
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

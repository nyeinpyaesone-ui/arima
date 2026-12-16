use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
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
    use super::*;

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
        let over_return_state: String =
            sqlx::query_scalar("SELECT status FROM purchase_returns WHERE tenant_id=$1 AND id=$2")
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

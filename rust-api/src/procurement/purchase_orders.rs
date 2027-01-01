use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

use super::{PurchaseOrderInput, authorized, begin_tenant, error, idempotency_key};

/// Resolves and validates the UOM for a purchase order line.
/// Returns the UOM ID to use, or an error response if the UOM is invalid.
async fn resolve_uom(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    provided_uom_id: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    // Fetch item's base_uom code
    let base_uom_code: String = sqlx::query_scalar(
        "SELECT base_uom FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active",
    )
    .bind(tenant_id)
    .bind(item_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?
    .ok_or_else(|| error(StatusCode::CONFLICT, "item not found or inactive"))?;

    if let Some(uom_id) = provided_uom_id {
        // Fetch the provided UOM's code
        let uom_code: String = sqlx::query_scalar(
            "SELECT code FROM units_of_measure WHERE tenant_id=$1 AND id=$2 AND is_active",
        )
        .bind(tenant_id)
        .bind(uom_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?
        .ok_or_else(|| error(StatusCode::CONFLICT, "provided UOM not found or inactive"))?;

        // Validate: UOM matches base_uom OR conversion exists
        if uom_code == base_uom_code {
            return Ok(uom_id);
        }

        // Check for conversion from provided UOM to base_uom
        let base_uom_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM units_of_measure WHERE tenant_id=$1 AND code=$2 AND is_active",
        )
        .bind(tenant_id)
        .bind(&base_uom_code)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

        let conversion_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM item_uom_conversions WHERE tenant_id=$1 AND item_id=$2 AND from_uom_id=$3 AND to_uom_id=$4)",
        )
        .bind(tenant_id)
        .bind(item_id)
        .bind(uom_id)
        .bind(base_uom_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

        if conversion_exists {
            return Ok(uom_id);
        }

        return Err(error(
            StatusCode::CONFLICT,
            "provided UOM does not match item's base UOM and no conversion exists",
        ));
    }

    // No UOM provided: use item's base_uom
    let base_uom_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM units_of_measure WHERE tenant_id=$1 AND code=$2 AND is_active",
    )
    .bind(tenant_id)
    .bind(&base_uom_code)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

    Ok(base_uom_id)
}

pub(super) async fn create_purchase_order(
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
    // `input.lines` is validated to 1..=500 above. Do not pre-size this buffer from
    // request input: CodeQL's `uncontrolled-allocation-size` query treats any
    // `with_capacity` argument derived from request data as a finding, even when the
    // value is clamped. Growing the vector as lines are inserted is bounded by the
    // same validation.
    let mut line_ids = Vec::new();
    for (index, line) in input.lines.iter().enumerate() {
        let line_id = Uuid::new_v4();
        // Resolve and validate UOM
        let uom_id =
            match resolve_uom(&mut tx, principal.tenant_id, line.item_id, line.uom_id).await {
                Ok(id) => id,
                Err(response) => return response.into_response(),
            };
        let result = sqlx::query("INSERT INTO purchase_order_lines(id,tenant_id,purchase_order_id,line_number,item_id,description,quantity_ordered,unit_price,uom_id) SELECT $1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9 WHERE EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$5 AND is_active)")
            .bind(line_id).bind(principal.tenant_id).bind(order_id).bind((index + 1) as i32)
            .bind(line.item_id).bind(line.description.as_deref().unwrap_or(""))
            .bind(&line.quantity).bind(&line.unit_price).bind(uom_id).execute(&mut *tx).await;
        if !matches!(result, Ok(ref query_result) if query_result.rows_affected() == 1) {
            return error(
                StatusCode::CONFLICT,
                "purchase order line has invalid item, quantity, unit price or UOM",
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

pub(super) async fn list_purchase_orders(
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

pub(super) async fn get_purchase_order(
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

pub(super) async fn approve_purchase_order(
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

pub(super) async fn cancel_purchase_order(
    Path(order_id): Path<Uuid>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.purchase_orders.cancel").await {
            Ok(value) => value,
            Err(status) => return error(status, "authorization failed").into_response(),
        };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "Idempotency-Key required").into_response(),
    };
    let request = json!({"purchase_order_id":order_id,"action":"cancel"});
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    let principal = match authorized(&headers, &mut tx, "procurement.purchase_orders.cancel").await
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
    // Check if PO exists and get status, also check for goods receipts
    let row = sqlx::query(
        "SELECT po.status FROM purchase_orders po
         WHERE po.tenant_id=$1 AND po.id=$2
         FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(value)) => value,
        Ok(None) => {
            return error(StatusCode::NOT_FOUND, "purchase order not found").into_response();
        }
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    let status: String = row.get("status");
    // Only DRAFT or APPROVED (with no receipts) can be cancelled
    if status != "DRAFT" && status != "APPROVED" {
        return error(
            StatusCode::CONFLICT,
            "only DRAFT or APPROVED purchase orders can be cancelled",
        )
        .into_response();
    }
    // Check for goods receipts if APPROVED
    if status == "APPROVED" {
        let has_receipts = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM goods_receipts WHERE tenant_id=$1 AND purchase_order_id=$2)",
        )
        .bind(principal.tenant_id)
        .bind(order_id)
        .fetch_one(&mut *tx)
        .await;
        let has_receipts = match has_receipts {
            Ok(value) => value,
            Err(_) => {
                return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                    .into_response();
            }
        };
        if has_receipts {
            return error(
                StatusCode::CONFLICT,
                "cannot cancel APPROVED purchase order with goods receipts; use returns instead",
            )
            .into_response();
        }
    }
    let row = sqlx::query(
        "UPDATE purchase_orders SET status='CANCELLED' WHERE tenant_id=$1 AND id=$2 AND status IN ('DRAFT','APPROVED') RETURNING id,order_number",
    )
    .bind(principal.tenant_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(value)) => value,
        Ok(None) => {
            return error(
                StatusCode::CONFLICT,
                "purchase order not found or already cancelled",
            )
            .into_response();
        }
        Err(_) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
        }
    };
    let response = json!({"id":row.get::<Uuid,_>("id"),"order_number":row.get::<String,_>("order_number"),"status":"CANCELLED"});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "purchase_order.cancelled",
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

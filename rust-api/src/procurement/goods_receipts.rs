use std::collections::HashSet;

use axum::{
    Json,
    extract::State,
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

use super::{GoodsReceiptInput, idempotency_key};

pub(super) async fn post_goods_receipt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<GoodsReceiptInput>,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.goods_receipts.post").await {
            Ok(value) => value,
            Err(status) => {
                return domain::error_response(status, "authorization failed").into_response();
            }
        };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "Idempotency-Key required").into_response();
        }
    };
    if input.receipt_number.trim().is_empty()
        || input.receipt_number.trim().chars().count() > 48
        || input.lines.is_empty()
        || input.lines.len() > 500
    {
        return domain::error_response(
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
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "a purchase order line may appear only once per receipt",
        )
        .into_response();
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => {
            return domain::error_response(StatusCode::BAD_REQUEST, "invalid request")
                .into_response();
        }
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "procurement.goods_receipts.post")
    {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "idempotency conflict").into_response();
        }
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
            return domain::error_response(StatusCode::NOT_FOUND, "purchase order not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if order_status != "APPROVED" && order_status != "PARTIALLY_RECEIVED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only approved purchase orders can receive goods",
        )
        .into_response();
    }
    let receipt_id = Uuid::new_v4();
    if sqlx::query("INSERT INTO goods_receipts(id,tenant_id,purchase_order_id,receipt_number,received_by) VALUES($1,$2,$3,$4,$5)")
        .bind(receipt_id).bind(principal.tenant_id).bind(input.purchase_order_id)
        .bind(input.receipt_number.trim()).bind(principal.user_id).execute(&mut *tx).await.is_err() {
        return domain::error_response(StatusCode::CONFLICT, "receipt number already exists or receipt is invalid").into_response();
    }
    for line in &input.lines {
        let po_line = sqlx::query("SELECT item_id,quantity_ordered::text,quantity_received::text FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3 FOR UPDATE")
            .bind(principal.tenant_id).bind(input.purchase_order_id).bind(line.purchase_order_line_id)
            .fetch_optional(&mut *tx).await;
        let po_line = match po_line {
            Ok(Some(row)) => row,
            Ok(None) => {
                return domain::error_response(
                    StatusCode::NOT_FOUND,
                    "purchase order line not found",
                )
                .into_response();
            }
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database unavailable",
                )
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
            return domain::error_response(StatusCode::CONFLICT, "receipt quantity must be positive and cannot exceed the remaining ordered quantity").into_response();
        }
        let movement_id = Uuid::new_v4();
        if sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) SELECT $1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'PROCUREMENT_RECEIPT',$6,$7 WHERE EXISTS (SELECT 1 FROM warehouses WHERE tenant_id=$2 AND id=$3 AND is_active) AND EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$4 AND is_active)")
            .bind(movement_id).bind(principal.tenant_id).bind(line.warehouse_id).bind(item_id)
            .bind(&line.quantity).bind(receipt_id.to_string()).bind(principal.user_id)
            .execute(&mut *tx).await.is_err() {
            return domain::error_response(StatusCode::CONFLICT, "stock receipt rejected; verify active warehouse, item and quantity").into_response();
        }
        if sqlx::query("UPDATE purchase_order_lines SET quantity_received=quantity_received+$4::numeric WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3")
            .bind(principal.tenant_id).bind(input.purchase_order_id).bind(line.purchase_order_line_id)
            .bind(&line.quantity).execute(&mut *tx).await.is_err() {
            return domain::error_response(StatusCode::CONFLICT, "purchase order receipt quantity update failed").into_response();
        }
        // Validate UOM belongs to this tenant if provided.
        if let Some(uom_id) = line.uom_id {
            let uom_exists = sqlx::query_scalar::<_, bool>(
                "SELECT is_active FROM units_of_measure WHERE tenant_id=$1 AND id=$2",
            )
            .bind(principal.tenant_id)
            .bind(uom_id)
            .fetch_optional(&mut *tx)
            .await;
            if !matches!(uom_exists, Ok(Some(true))) {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "UOM is inactive or not found in this tenant",
                )
                .into_response();
            }
        }
        if sqlx::query("INSERT INTO goods_receipt_lines(id,tenant_id,goods_receipt_id,purchase_order_line_id,warehouse_id,item_id,quantity,uom_id,stock_movement_id) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8,$9)")
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(receipt_id).bind(line.purchase_order_line_id)
            .bind(line.warehouse_id).bind(item_id).bind(&line.quantity).bind(line.uom_id).bind(movement_id)
            .execute(&mut *tx).await.is_err() {
            return domain::error_response(StatusCode::CONFLICT, "goods receipt line rejected").into_response();
        }
    }
    let updated = sqlx::query("UPDATE purchase_orders po SET status=CASE WHEN EXISTS (SELECT 1 FROM purchase_order_lines pol WHERE pol.tenant_id=po.tenant_id AND pol.purchase_order_id=po.id AND pol.quantity_received < pol.quantity_ordered) THEN 'PARTIALLY_RECEIVED' ELSE 'RECEIVED' END WHERE po.tenant_id=$1 AND po.id=$2 RETURNING status")
        .bind(principal.tenant_id).bind(input.purchase_order_id).fetch_one(&mut *tx).await;
    let status: String = match updated {
        Ok(row) => row.get("status"),
        Err(_) => {
            return domain::error_response(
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

pub(super) async fn list_goods_receipts(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let principal =
        match domain::authorize(&headers, &pool, "procurement.goods_receipts.read").await {
            Ok(value) => value,
            Err(status) => {
                return domain::error_response(status, "authorization failed").into_response();
            }
        };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "procurement.goods_receipts.read")
    {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows = sqlx::query("SELECT gr.id,gr.receipt_number,gr.purchase_order_id,gr.status,gr.received_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',gl.id,'item_id',gl.item_id,'quantity',gl.quantity::text,'warehouse_id',gl.warehouse_id,'uom_id',gl.uom_id) ORDER BY gl.id) FROM goods_receipt_lines gl WHERE gl.tenant_id=gr.tenant_id AND gl.goods_receipt_id=gr.id),'[]'::jsonb) AS lines FROM goods_receipts gr WHERE gr.tenant_id=$1 ORDER BY gr.received_at DESC LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|row| json!({
            "id":row.get::<Uuid,_>("id"), "receipt_number":row.get::<String,_>("receipt_number"),
            "purchase_order_id":row.get::<Uuid,_>("purchase_order_id"), "status":row.get::<String,_>("status"),
            "received_at":row.get::<String,_>("received_at"), "lines":row.get::<Value,_>("lines")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

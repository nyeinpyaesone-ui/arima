use std::collections::HashSet;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

use super::{GoodsReceiptInput, authorized, begin_tenant, error, idempotency_key};

/// Resolves and validates the UOM for a goods receipt line.
/// Returns the UOM ID to use and the quantity converted to base UOM, or an error response.
async fn resolve_gr_uom(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    po_line_id: Uuid,
    provided_uom_id: Option<Uuid>,
    provided_quantity: &str,
) -> Result<(Uuid, String), axum::response::Response> {
    // Fetch PO line's uom_id, item_id, quantity_ordered, quantity_received
    let po_line = sqlx::query(
        "SELECT uom_id, item_id, quantity_ordered::text, quantity_received::text
         FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(tenant_id)
    .bind(po_line_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?
    .ok_or_else(|| error(StatusCode::NOT_FOUND, "purchase order line not found"))?;

    let po_uom_id: Uuid = po_line.get("uom_id");
    let item_id: Uuid = po_line.get("item_id");
    let qty_ordered: String = po_line.get("quantity_ordered");
    let qty_received: String = po_line.get("quantity_received");

    if let Some(uom_id) = provided_uom_id {
        // Validate: GR uom_id == PO line uom_id OR conversion exists
        if uom_id == po_uom_id {
            // Same UOM as PO line, check remaining quantity
            let remaining = sqlx::query_scalar::<_, bool>(
                "SELECT $1::numeric > 0 AND $1::numeric <= $2::numeric - $3::numeric",
            )
            .bind(provided_quantity)
            .bind(&qty_ordered)
            .bind(&qty_received)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

            if !remaining {
                return Err(error(
                    StatusCode::CONFLICT,
                    "receipt quantity must be positive and cannot exceed the remaining ordered quantity",
                ));
            }
            // Convert to base UOM for stock
            let base_quantity =
                convert_to_base_uom(tx, tenant_id, item_id, uom_id, provided_quantity).await?;
            return Ok((uom_id, base_quantity));
        }

        // Check for conversion from provided UOM to PO line UOM
        let conversion_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM item_uom_conversions WHERE tenant_id=$1 AND item_id=$2 AND from_uom_id=$3 AND to_uom_id=$4)",
        )
        .bind(tenant_id)
        .bind(item_id)
        .bind(uom_id)
        .bind(po_uom_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

        if conversion_exists {
            // Check remaining quantity in PO line UOM (convert provided qty to PO UOM)
            let po_quantity =
                convert_uom(tx, tenant_id, item_id, uom_id, po_uom_id, provided_quantity).await?;
            let remaining = sqlx::query_scalar::<_, bool>(
                "SELECT $1::numeric > 0 AND $1::numeric <= $2::numeric - $3::numeric",
            )
            .bind(&po_quantity)
            .bind(&qty_ordered)
            .bind(&qty_received)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

            if !remaining {
                return Err(error(
                    StatusCode::CONFLICT,
                    "receipt quantity must be positive and cannot exceed the remaining ordered quantity",
                ));
            }
            // Convert to base UOM for stock
            let base_quantity =
                convert_to_base_uom(tx, tenant_id, item_id, uom_id, provided_quantity).await?;
            return Ok((uom_id, base_quantity));
        }

        return Err(error(
            StatusCode::CONFLICT,
            "provided UOM does not match PO line UOM and no conversion exists",
        ));
    }

    // No UOM provided: use PO line's uom_id
    let remaining = sqlx::query_scalar::<_, bool>(
        "SELECT $1::numeric > 0 AND $1::numeric <= $2::numeric - $3::numeric",
    )
    .bind(provided_quantity)
    .bind(&qty_ordered)
    .bind(&qty_received)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

    if !remaining {
        return Err(error(
            StatusCode::CONFLICT,
            "receipt quantity must be positive and cannot exceed the remaining ordered quantity",
        ));
    }

    // Convert to base UOM for stock
    let base_quantity =
        convert_to_base_uom(tx, tenant_id, item_id, po_uom_id, provided_quantity).await?;
    Ok((po_uom_id, base_quantity))
}

/// Convert quantity from one UOM to another using item_uom_conversions
async fn convert_uom(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    from_uom_id: Uuid,
    to_uom_id: Uuid,
    quantity: &str,
) -> Result<String, axum::response::Response> {
    if from_uom_id == to_uom_id {
        return Ok(quantity.to_string());
    }

    let factor: String = sqlx::query_scalar(
        "SELECT factor::text FROM item_uom_conversions WHERE tenant_id=$1 AND item_id=$2 AND from_uom_id=$3 AND to_uom_id=$4",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(from_uom_id)
    .bind(to_uom_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?
    .ok_or_else(|| error(StatusCode::CONFLICT, "UOM conversion not found"))?;

    // Multiply quantity by factor
    let result: String = sqlx::query_scalar("SELECT ($1::numeric * $2::numeric)::text")
        .bind(quantity)
        .bind(&factor)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

    Ok(result)
}

/// Convert quantity from provided UOM to item's base UOM
async fn convert_to_base_uom(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    from_uom_id: Uuid,
    quantity: &str,
) -> Result<String, axum::response::Response> {
    // Get item's base UOM
    let base_uom_code: String = sqlx::query_scalar(
        "SELECT base_uom FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active",
    )
    .bind(tenant_id)
    .bind(item_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

    let base_uom_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM units_of_measure WHERE tenant_id=$1 AND code=$2 AND is_active",
    )
    .bind(tenant_id)
    .bind(&base_uom_code)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))?;

    convert_uom(tx, tenant_id, item_id, from_uom_id, base_uom_id, quantity).await
}

pub(super) async fn post_goods_receipt(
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
        // Validate lot_number length
        if let Some(ref lot) = line.lot_number {
            if lot.len() > 64 {
                return error(
                    StatusCode::BAD_REQUEST,
                    "lot_number must be at most 64 characters",
                )
                .into_response();
            }
        }
        // Validate serial_number length
        if let Some(ref serial) = line.serial_number {
            if serial.len() > 128 {
                return error(
                    StatusCode::BAD_REQUEST,
                    "serial_number must be at most 128 characters",
                )
                .into_response();
            }
        }
        // Validate expiry_date is not in the past
        if let Some(expiry) = line.expiry_date {
            if expiry < NaiveDate::from(Utc::now().date_naive()) {
                return error(StatusCode::BAD_REQUEST, "expiry_date cannot be in the past")
                    .into_response();
            }
        }

        // Resolve UOM and convert quantity to base UOM
        let (uom_id, base_quantity) = match resolve_gr_uom(
            &mut tx,
            principal.tenant_id,
            line.purchase_order_line_id,
            line.uom_id,
            &line.quantity,
        )
        .await
        {
            Ok(result) => result,
            Err(response) => return response.into_response(),
        };

        let po_line = sqlx::query("SELECT item_id FROM purchase_order_lines WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3 FOR UPDATE")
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

        let movement_id = Uuid::new_v4();
        if sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) SELECT $1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'PROCUREMENT_RECEIPT',$6,$7 WHERE EXISTS (SELECT 1 FROM warehouses WHERE tenant_id=$2 AND id=$3 AND is_active) AND EXISTS (SELECT 1 FROM inventory_items WHERE tenant_id=$2 AND id=$4 AND is_active)")
            .bind(movement_id).bind(principal.tenant_id).bind(line.warehouse_id).bind(item_id)
            .bind(&base_quantity).bind(receipt_id.to_string()).bind(principal.user_id)
            .execute(&mut *tx).await.is_err() {
            return error(StatusCode::CONFLICT, "stock receipt rejected; verify active warehouse, item and quantity").into_response();
        }
        if sqlx::query("UPDATE purchase_order_lines SET quantity_received=quantity_received+$4::numeric WHERE tenant_id=$1 AND purchase_order_id=$2 AND id=$3")
            .bind(principal.tenant_id).bind(input.purchase_order_id).bind(line.purchase_order_line_id)
            .bind(&line.quantity).execute(&mut *tx).await.is_err() {
            return error(StatusCode::CONFLICT, "purchase order receipt quantity update failed").into_response();
        }
        if sqlx::query("INSERT INTO goods_receipt_lines(id,tenant_id,goods_receipt_id,purchase_order_line_id,warehouse_id,item_id,quantity,stock_movement_id,uom_id,lot_number,serial_number,expiry_date) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8,$9,$10,$11,$12)")
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(receipt_id).bind(line.purchase_order_line_id)
            .bind(line.warehouse_id).bind(item_id).bind(&line.quantity).bind(movement_id)
            .bind(uom_id).bind(&line.lot_number).bind(&line.serial_number).bind(&line.expiry_date)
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

pub(super) async fn list_goods_receipts(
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

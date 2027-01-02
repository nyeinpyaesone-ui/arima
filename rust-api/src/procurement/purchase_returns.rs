use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Column, Row};
use uuid::Uuid;

use crate::inventory::stock_movements::{NewStockMovement, record_stock_movement};
use crate::validation::positive_decimal;
use crate::{AppState, domain};

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct ReturnLine {
    source_line_id: Uuid,
    quantity: String,
}
#[derive(Debug, Deserialize, Serialize)]
pub(super) struct ReturnInput {
    source_id: Uuid,
    return_number: String,
    reason: String,
    lines: Vec<ReturnLine>,
}

pub(super) async fn list_purchase_returns(State(s): State<AppState>, h: HeaderMap) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "procurement.returns.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "procurement.returns.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows = sqlx::query(
        "SELECT id,return_number,purchase_order_id,goods_receipt_id,reason,status,created_at::text FROM purchase_returns WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    let mut v = serde_json::Map::new();
                    for col in r.columns() {
                        let n = col.name();
                        if let Ok(x) = r.try_get::<String, _>(n) {
                            v.insert(n.to_owned(), json!(x));
                        } else if let Ok(x) = r.try_get::<Uuid, _>(n) {
                            v.insert(n.to_owned(), json!(x));
                        }
                    }
                    Value::Object(v)
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

pub(super) async fn create_purchase_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ReturnInput>,
) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "procurement.returns.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if i.return_number.trim().is_empty()
        || i.return_number.trim().chars().count() > 48
        || i.reason.trim().is_empty()
        || i.reason.trim().chars().count() > 255
        || i.lines.is_empty()
        || i.lines.len() > 500
        || i.lines.iter().any(|l| !positive_decimal(&l.quantity))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "return number, reason and positive quantity lines are required",
        );
    }
    let req = match serde_json::to_value(&i) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "procurement.returns.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &req).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let source = sqlx::query(
        "SELECT id,status,purchase_order_id FROM goods_receipts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(i.source_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(src)) = source else {
        return domain::error_response(
            StatusCode::CONFLICT,
            "source shipment or goods receipt not found",
        );
    };
    if src.get::<String, _>("status") != "POSTED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "returns require a posted source document",
        );
    }
    let parent: Uuid = src.get("purchase_order_id");
    let id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO purchase_returns(id,tenant_id,purchase_order_id,goods_receipt_id,return_number,reason,created_by) VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(parent)
    .bind(i.source_id)
    .bind(i.return_number.trim())
    .bind(i.reason.trim())
    .bind(p.user_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "return number or header violates tenant constraints",
        );
    }
    for line in &i.lines {
        let source_line = sqlx::query(
            "SELECT item_id,warehouse_id FROM goods_receipt_lines WHERE tenant_id=$1 AND goods_receipt_id=$2 AND id=$3",
        )
        .bind(p.tenant_id)
        .bind(i.source_id)
        .bind(line.source_line_id)
        .fetch_optional(&mut *tx)
        .await;
        let Ok(Some(source_line)) = source_line else {
            return domain::error_response(
                StatusCode::CONFLICT,
                "return line does not belong to the source document",
            );
        };
        let item: Uuid = source_line.get("item_id");
        let warehouse: Uuid = source_line.get("warehouse_id");
        let ins = sqlx::query("INSERT INTO purchase_return_lines(id,tenant_id,return_id,goods_receipt_line_id,item_id,warehouse_id,quantity) VALUES($1,$2,$3,$4,$5,$6,$7::numeric)")
            .bind(Uuid::new_v4())
            .bind(p.tenant_id)
            .bind(id)
            .bind(line.source_line_id)
            .bind(item)
            .bind(warehouse)
            .bind(&line.quantity)
            .execute(&mut *tx)
            .await;
        if ins.is_err() {
            return domain::error_response(
                StatusCode::CONFLICT,
                "duplicate or invalid return line",
            );
        }
    }
    let b = json!({"id":id,"return_number":i.return_number.trim(),"status":"DRAFT","line_count":i.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "purchase_return.created",
        "purchase_return",
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, b.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(b)).into_response()
}

pub(super) async fn post_purchase_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "procurement.returns.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "procurement.returns.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"action":"post_return","id":id,"kind":"purchase_returns"});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &req).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let header = sqlx::query(
        "SELECT goods_receipt_id,status FROM purchase_returns WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(hdr)) = header else {
        return domain::error_response(StatusCode::NOT_FOUND, "return document not found");
    };
    if hdr.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft returns can be posted");
    };
    let source_id: Uuid = hdr.get("goods_receipt_id");
    let source =
        sqlx::query("SELECT * FROM goods_receipts WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(p.tenant_id)
            .bind(source_id)
            .fetch_optional(&mut *tx)
            .await;
    let Ok(Some(src)) = source else {
        return domain::error_response(StatusCode::CONFLICT, "source document missing");
    };
    if src.get::<String, _>("status") != "POSTED" {
        return domain::error_response(StatusCode::CONFLICT, "source document is not posted");
    };
    let lines = sqlx::query(
        "SELECT id,goods_receipt_line_id,item_id,quantity::text AS quantity FROM purchase_return_lines WHERE tenant_id=$1 AND return_id=$2 ORDER BY id FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await;
    let Ok(lines) = lines else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "return lines unavailable");
    };
    if lines.is_empty() {
        return domain::error_response(StatusCode::CONFLICT, "return has no lines");
    };
    let return_source = id.to_string();
    for line in &lines {
        let source_line_id: Uuid = line.get("goods_receipt_line_id");
        let item: Uuid = line.get("item_id");
        let amount: String = line.get("quantity");
        let original = sqlx::query(
            "SELECT quantity::text,item_id,warehouse_id FROM goods_receipt_lines WHERE tenant_id=$1 AND id=$2 AND goods_receipt_id=$3 FOR UPDATE",
        )
        .bind(p.tenant_id)
        .bind(source_line_id)
        .bind(source_id)
        .fetch_optional(&mut *tx)
        .await;
        let Ok(Some(orig)) = original else {
            return domain::error_response(StatusCode::CONFLICT, "return source line not found");
        };
        let original_qty: String = orig.get("quantity");
        if orig.get::<Uuid, _>("item_id") != item {
            return domain::error_response(
                StatusCode::CONFLICT,
                "return item does not match the source line",
            );
        };
        let returned = sqlx::query_scalar::<_, String>(
            "SELECT COALESCE(SUM(rl.quantity),0)::text FROM purchase_return_lines rl JOIN purchase_returns rh ON rh.tenant_id=rl.tenant_id AND rh.id=rl.return_id WHERE rl.tenant_id=$1 AND rl.goods_receipt_line_id=$2 AND rh.status='POSTED'",
        )
        .bind(p.tenant_id)
        .bind(source_line_id)
        .fetch_one(&mut *tx)
        .await;
        let Ok(returned) = returned else {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "prior returns unavailable",
            );
        };
        let allowed =
            sqlx::query_scalar::<_, bool>("SELECT $1::numeric <= $2::numeric-$3::numeric")
                .bind(&amount)
                .bind(&original_qty)
                .bind(&returned)
                .fetch_one(&mut *tx)
                .await;
        if !matches!(allowed, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "return quantity exceeds remaining source quantity",
            );
        };
        let warehouse_id: Uuid = orig.get("warehouse_id");
        let movement = record_stock_movement(
            &mut tx,
            p.tenant_id,
            NewStockMovement {
                warehouse_id,
                item_id: item,
                movement_type: "ISSUE",
                direction: "OUT",
                quantity: &amount,
                unit_cost: None,
                source_type: Some("PURCHASE_RETURN"),
                source_id: Some(&return_source),
                created_by: p.user_id,
            },
        )
        .await;
        let movement_id: Uuid = match movement {
            Ok(r) => r,
            Err(_) => {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "return stock movement rejected by stock balance",
                );
            }
        };
        if sqlx::query(
            "UPDATE purchase_return_lines SET stock_movement_id=$1 WHERE tenant_id=$2 AND id=$3",
        )
        .bind(movement_id)
        .bind(p.tenant_id)
        .bind(line.get::<Uuid, _>("id"))
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "return movement link failed",
            );
        }
    }
    if sqlx::query(
        "UPDATE purchase_returns SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "return status update failed",
        );
    }
    let b = json!({"id":id,"status":"POSTED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "purchase_return.posted",
        "purchase_return",
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, b.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(b)).into_response()
}

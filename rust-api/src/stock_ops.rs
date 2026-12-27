use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Debug, Deserialize, Serialize)]
struct TransferLine {
    item_id: Uuid,
    quantity: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct TransferInput {
    transfer_number: String,
    source_warehouse_id: Uuid,
    target_warehouse_id: Uuid,
    lines: Vec<TransferLine>,
}

#[derive(Debug, Deserialize, Serialize)]
struct AdjustmentLine {
    item_id: Uuid,
    direction: String,
    quantity: String,
    unit_cost: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct AdjustmentInput {
    adjustment_number: String,
    warehouse_id: Uuid,
    reason: String,
    lines: Vec<AdjustmentLine>,
}

fn key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn decimal(value: &str, positive: bool) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 16
        || !whole.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    if fraction
        .is_some_and(|v| v.is_empty() || v.len() > 4 || !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    !positive
        || whole.bytes().any(|b| b != b'0')
        || fraction.is_some_and(|v| v.bytes().any(|b| b != b'0'))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/inventory/stock/transfers",
            get(list_transfers).post(create_transfer),
        )
        .route("/inventory/stock/transfers/{id}/post", post(post_transfer))
        .route(
            "/inventory/stock/adjustments",
            get(list_adjustments).post(create_adjustment),
        )
        .route(
            "/inventory/stock/adjustments/{id}/post",
            post(post_adjustment),
        )
}

async fn list_transfers(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.transfers.read").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.transfers.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows=sqlx::query("SELECT t.id,t.transfer_number,t.source_warehouse_id,t.target_warehouse_id,t.status,t.created_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('item_id',l.item_id,'quantity',l.quantity::text) ORDER BY l.line_number) FROM stock_transfer_lines l WHERE l.tenant_id=t.tenant_id AND l.transfer_id=t.id),'[]'::jsonb) lines FROM stock_transfers t WHERE t.tenant_id=$1 ORDER BY t.created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"transfer_number":r.get::<String,_>("transfer_number"),"source_warehouse_id":r.get::<Uuid,_>("source_warehouse_id"),"target_warehouse_id":r.get::<Uuid,_>("target_warehouse_id"),"status":r.get::<String,_>("status"),"created_at":r.get::<String,_>("created_at"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}

async fn create_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<TransferInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.transfers.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.transfer_number.trim().is_empty()
        || input.transfer_number.len() > 48
        || input.source_warehouse_id == input.target_warehouse_id
        || input.lines.is_empty()
        || input.lines.len() > 500
        || input.lines.iter().any(|l| !decimal(&l.quantity, true))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "transfer requires a number, distinct warehouses and 1..=500 positive quantity lines",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.transfers.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let warehouses = sqlx::query(
        "SELECT id FROM warehouses WHERE tenant_id=$1 AND is_active AND id=ANY($2) FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(vec![input.source_warehouse_id, input.target_warehouse_id])
    .fetch_all(&mut *tx)
    .await;
    if warehouses.map_or(true, |v| v.len() != 2) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "both transfer warehouses must be active in this tenant",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO stock_transfers(id,tenant_id,transfer_number,source_warehouse_id,target_warehouse_id,created_by) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(p.tenant_id).bind(input.transfer_number.trim()).bind(input.source_warehouse_id).bind(input.target_warehouse_id).bind(p.user_id).execute(&mut *tx).await.is_err(){
        return domain::error_response(StatusCode::CONFLICT,"transfer number or header violates tenant constraints");
    }
    for (i, line) in input.lines.iter().enumerate() {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM inventory_items WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(line.item_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "transfer line references an inactive or unknown item",
            );
        }
        if sqlx::query("INSERT INTO stock_transfer_lines(id,tenant_id,transfer_id,line_number,item_id,quantity) VALUES($1,$2,$3,$4,$5,$6::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind((i+1) as i32).bind(line.item_id).bind(&line.quantity).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::BAD_REQUEST,"invalid transfer line");
        }
    }
    let body = json!({"id":id,"transfer_number":input.transfer_number.trim(),"status":"DRAFT","line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "stock_transfer.created",
        "stock_transfer",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, body.clone())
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
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn post_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.transfers.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    let request = json!({"action":"post_stock_transfer","id":id});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.transfers.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let header=sqlx::query("SELECT transfer_number,source_warehouse_id,target_warehouse_id,status FROM stock_transfers WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let Ok(Some(h)) = header else {
        return domain::error_response(StatusCode::NOT_FOUND, "transfer not found");
    };
    if h.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft transfers can be posted");
    }
    let lines=sqlx::query("SELECT item_id,quantity::text FROM stock_transfer_lines WHERE tenant_id=$1 AND transfer_id=$2 ORDER BY line_number")
        .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    let Ok(lines) = lines else {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "transfer lines unavailable",
        );
    };
    if lines.is_empty() {
        return domain::error_response(StatusCode::CONFLICT, "transfer has no lines");
    }
    let source: Uuid = h.get("source_warehouse_id");
    let target: Uuid = h.get("target_warehouse_id");
    for line in &lines {
        let item: Uuid = line.get("item_id");
        let qty: String = line.get("quantity");
        let movement=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,'ISSUE','OUT',$5::numeric,'STOCK_TRANSFER',$6,$7)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(source).bind(item).bind(&qty).bind(id.to_string()).bind(p.user_id).execute(&mut *tx).await;
        if movement.is_err() {
            return domain::error_response(
                StatusCode::CONFLICT,
                "insufficient source stock or invalid outbound movement",
            );
        }
        if sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'STOCK_TRANSFER',$6,$7)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(target).bind(item).bind(&qty).bind(id.to_string()).bind(p.user_id).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"inbound transfer movement failed");
        }
    }
    if sqlx::query("UPDATE stock_transfers SET status='POSTED' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "transfer state update failed",
        );
    }
    let body = json!({"id":id,"status":"POSTED","line_count":lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "stock_transfer.posted",
        "stock_transfer",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
    (StatusCode::OK, Json(body)).into_response()
}

async fn list_adjustments(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.adjustments.read").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.adjustments.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows=sqlx::query("SELECT a.id,a.adjustment_number,a.warehouse_id,a.reason,a.status,a.created_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('item_id',l.item_id,'direction',l.direction,'quantity',l.quantity::text,'unit_cost',l.unit_cost::text) ORDER BY l.line_number) FROM stock_adjustment_lines l WHERE l.tenant_id=a.tenant_id AND l.adjustment_id=a.id),'[]'::jsonb) lines FROM stock_adjustments a WHERE a.tenant_id=$1 ORDER BY a.created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"adjustment_number":r.get::<String,_>("adjustment_number"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"reason":r.get::<String,_>("reason"),"status":r.get::<String,_>("status"),"created_at":r.get::<String,_>("created_at"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}

async fn create_adjustment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<AdjustmentInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.adjustments.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.adjustment_number.trim().is_empty()
        || input.adjustment_number.len() > 48
        || input.reason.trim().is_empty()
        || input.lines.is_empty()
        || input.lines.len() > 500
        || input.lines.iter().any(|l| {
            !(l.direction == "IN" || l.direction == "OUT")
                || !decimal(&l.quantity, true)
                || l.unit_cost.as_deref().is_some_and(|v| !decimal(v, false))
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "adjustment requires a number, reason and valid positive quantity lines",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.adjustments.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let warehouse = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM warehouses WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.warehouse_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(warehouse, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active warehouse not found in this tenant",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO stock_adjustments(id,tenant_id,adjustment_number,warehouse_id,reason,created_by) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(p.tenant_id).bind(input.adjustment_number.trim()).bind(input.warehouse_id).bind(input.reason.trim()).bind(p.user_id).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"adjustment number or header violates tenant constraints");}
    for (i, line) in input.lines.iter().enumerate() {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM inventory_items WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(line.item_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "adjustment line references an inactive or unknown item",
            );
        }
        if sqlx::query("INSERT INTO stock_adjustment_lines(id,tenant_id,adjustment_id,line_number,item_id,direction,quantity,unit_cost) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind((i+1) as i32).bind(line.item_id).bind(&line.direction).bind(&line.quantity).bind(line.unit_cost.as_deref()).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::BAD_REQUEST,"invalid stock adjustment line");
        }
    }
    let body = json!({"id":id,"adjustment_number":input.adjustment_number.trim(),"status":"DRAFT","line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "stock_adjustment.created",
        "stock_adjustment",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, body.clone())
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
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn post_adjustment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "inventory.adjustments.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    let request = json!({"action":"post_stock_adjustment","id":id});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "inventory.adjustments.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let header = sqlx::query(
        "SELECT warehouse_id,status FROM stock_adjustments WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(h)) = header else {
        return domain::error_response(StatusCode::NOT_FOUND, "adjustment not found");
    };
    if h.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only draft adjustments can be posted",
        );
    }
    let warehouse: Uuid = h.get("warehouse_id");
    let lines=sqlx::query("SELECT item_id,direction,quantity::text,unit_cost::text FROM stock_adjustment_lines WHERE tenant_id=$1 AND adjustment_id=$2 ORDER BY line_number")
        .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    let Ok(lines) = lines else {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "adjustment lines unavailable",
        );
    };
    if lines.is_empty() {
        return domain::error_response(StatusCode::CONFLICT, "adjustment has no lines");
    }
    for line in &lines {
        let item: Uuid = line.get("item_id");
        let direction: String = line.get("direction");
        let qty: String = line.get("quantity");
        let cost: Option<String> = line.get("unit_cost");
        let (kind, dir) = if direction == "IN" {
            ("ADJUSTMENT_IN", "IN")
        } else {
            ("ADJUSTMENT_OUT", "OUT")
        };
        if sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,unit_cost,source_type,source_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,'STOCK_ADJUSTMENT',$9,$10)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(warehouse).bind(item).bind(kind).bind(dir).bind(&qty).bind(cost.as_deref()).bind(id.to_string()).bind(p.user_id).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::CONFLICT,"stock adjustment movement rejected by balance or ledger constraints");
        }
    }
    if sqlx::query("UPDATE stock_adjustments SET status='POSTED' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "adjustment state update failed",
        );
    }
    let body = json!({"id":id,"status":"POSTED","line_count":lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "stock_adjustment.posted",
        "stock_adjustment",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stock_quantities_require_positive_fixed_precision_decimals() {
        assert!(decimal("0.0001", true));
        assert!(!decimal("0", true));
        assert!(!decimal("-2", true));
        assert!(!decimal("1.00000", true));
        assert!(!decimal("NaN", true));
    }
}

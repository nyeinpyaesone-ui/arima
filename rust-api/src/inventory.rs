use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Deserialize)]
struct WarehouseInput {
    code: String,
    name: String,
    location: Option<String>,
}
#[derive(Deserialize)]
struct ItemInput {
    sku: String,
    name: String,
    base_uom: String,
    reorder_point: Option<String>,
    safety_stock: Option<String>,
}
#[derive(Deserialize)]
struct MovementInput {
    warehouse_id: Uuid,
    item_id: Uuid,
    quantity: String,
    unit_cost: Option<String>,
    source_type: Option<String>,
    source_id: Option<String>,
}
#[derive(Deserialize)]
struct ReservationInput {
    warehouse_id: Uuid,
    item_id: Uuid,
    reference_type: String,
    reference_id: String,
    quantity: String,
}
#[derive(Deserialize)]
struct StockRepairInput {
    reason: String,
}

#[derive(Deserialize)]
struct CycleCountInput {
    warehouse_id: Uuid,
    count_date: String,
    count_type: Option<String>,
}

#[derive(Deserialize)]
struct CycleCountLineInput {
    item_id: Uuid,
    counted_quantity: String,
    variance_reason: Option<String>,
}

fn repair_reason(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty() && value.chars().count() <= 500).then_some(value)
}
fn valid_idempotency_key(value: &str) -> bool {
    (8..=200).contains(&value.trim().len())
}

fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| valid_idempotency_key(v))
        .ok_or(StatusCode::BAD_REQUEST)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/inventory/warehouses",
            get(list_warehouses).post(create_warehouse),
        )
        .route("/inventory/items", get(list_items).post(create_item))
        .route("/inventory/stock/receipts", post(receive_stock))
        .route("/inventory/stock/issues", post(issue_stock))
        .route("/inventory/stock/reservations", post(reserve_stock))
        .route(
            "/inventory/stock/reservations/{id}/release",
            post(release_reservation),
        )
        .route(
            "/inventory/stock/reservations/{id}/consume",
            post(consume_reservation),
        )
        .route("/inventory/stock/balances", get(list_balances))
        .route(
            "/inventory/stock/reconciliation",
            get(reconcile_stock_balances),
        )
        .route(
            "/inventory/stock/reconciliation/repair",
            post(repair_stock_balances),
        )
        .route("/inventory/stock/movements", get(list_movements))
        .route(
            "/inventory/cycle-counts",
            get(list_cycle_counts).post(create_cycle_count),
        )
        .route("/inventory/cycle-counts/{id}", get(get_cycle_count))
        .route(
            "/inventory/cycle-counts/{id}/lines",
            post(add_cycle_count_line),
        )
        .route("/inventory/cycle-counts/{id}/post", post(post_cycle_count))
        .route(
            "/inventory/cycle-counts/{id}/approve",
            post(approve_cycle_count),
        )
        .route(
            "/inventory/cycle-counts/{id}/reject",
            post(reject_cycle_count),
        )
}

async fn list_warehouses(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.warehouses.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.warehouses.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows = sqlx::query(
        "SELECT id,code,name,location,is_active FROM warehouses WHERE tenant_id=$1 ORDER BY code",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"location":r.get::<String,_>("location"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_warehouse(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<WarehouseInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.warehouses.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"code":&input.code,"name":&input.name,"location":&input.location});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.warehouses.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let id = Uuid::new_v4();
    let r = sqlx::query(
        "INSERT INTO warehouses(id,tenant_id,code,name,location) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(input.code.trim())
    .bind(input.name.trim())
    .bind(input.location.as_deref().unwrap_or(""))
    .execute(&mut *tx)
    .await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "warehouse violates tenant or uniqueness constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"code":input.code,"name":input.name,"location":input.location.unwrap_or_default()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "warehouse.created",
        "warehouse",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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

async fn list_items(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.items.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.items.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT id,sku,name,base_uom,reorder_point::text,safety_stock::text,is_active FROM inventory_items WHERE tenant_id=$1 ORDER BY sku").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"sku":r.get::<String,_>("sku"),"name":r.get::<String,_>("name"),"base_uom":r.get::<String,_>("base_uom"),"reorder_point":r.get::<String,_>("reorder_point"),"safety_stock":r.get::<String,_>("safety_stock"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_item(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ItemInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.items.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"sku":&input.sku,"name":&input.name,"base_uom":&input.base_uom,"reorder_point":&input.reorder_point,"safety_stock":&input.safety_stock});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.items.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let id = Uuid::new_v4();
    let r=sqlx::query("INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom,reorder_point,safety_stock) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)")
        .bind(id).bind(p.tenant_id).bind(input.sku.trim()).bind(input.name.trim()).bind(input.base_uom.trim()).bind(input.reorder_point.as_deref().unwrap_or("0")).bind(input.safety_stock.as_deref().unwrap_or("0")).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "item violates tenant or quantity constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"sku":input.sku,"name":input.name,"base_uom":input.base_uom});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory_item.created",
        "inventory_item",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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

async fn movement(
    State(s): State<AppState>,
    h: HeaderMap,
    input: MovementInput,
    kind: &'static str,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(
        &h,
        &pool,
        if kind == "RECEIPT" {
            "inventory.stock.receive"
        } else {
            "inventory.stock.issue"
        },
    )
    .await
    {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"warehouse_id":input.warehouse_id,"item_id":input.item_id,"quantity":&input.quantity,"unit_cost":&input.unit_cost,"source_type":&input.source_type,"source_id":&input.source_id,"kind":kind});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(
        &p,
        if kind == "RECEIPT" {
            "inventory.stock.receive"
        } else {
            "inventory.stock.issue"
        },
    ) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let id = Uuid::new_v4();
    let active=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM warehouses w JOIN inventory_items i ON i.tenant_id=w.tenant_id WHERE w.tenant_id=$1 AND w.id=$2 AND i.id=$3 AND w.is_active AND i.is_active")
        .bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).fetch_one(&mut *tx).await;
    if !matches!(active, Ok(1)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "warehouse or item is inactive or unavailable",
        )
        .into_response();
    }
    // Application-level overselling guard: reject stock issues that would
    // drive quantity_on_hand below zero. The DB trigger is the final defense,
    // but checking here fails fast with a clear error and serializes concurrent
    // issues on the same balance row via FOR UPDATE.
    if kind == "ISSUE" {
        let sufficient: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3
               AND quantity_on_hand >= $4::numeric
             FOR UPDATE",
        )
        .bind(p.tenant_id)
        .bind(input.warehouse_id)
        .bind(input.item_id)
        .bind(&input.quantity)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(0);
        if sufficient == 0 {
            return domain::error_response(
                StatusCode::CONFLICT,
                "insufficient stock: requested quantity exceeds available on-hand balance",
            )
            .into_response();
        }
    }
    let (movement, direction) = if kind == "RECEIPT" {
        ("RECEIPT", "IN")
    } else {
        ("ISSUE", "OUT")
    };
    let r=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,unit_cost,source_type,source_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9,$10,$11)")
        .bind(id).bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).bind(movement).bind(direction).bind(&input.quantity).bind(input.unit_cost.as_deref()).bind(input.source_type.as_deref()).bind(input.source_id.as_deref()).bind(p.user_id).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "stock movement rejected: verify active entities and available quantity",
        )
        .into_response();
    }
    let response =
        json!({"id":id,"movement_type":movement,"direction":direction,"quantity":input.quantity});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        if kind == "RECEIPT" {
            "stock.received"
        } else {
            "stock.issued"
        },
        "stock_movement",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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
async fn receive_stock(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<MovementInput>,
) -> impl IntoResponse {
    movement(State(s), h, input, "RECEIPT").await
}
async fn issue_stock(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<MovementInput>,
) -> impl IntoResponse {
    movement(State(s), h, input, "ISSUE").await
}

async fn reserve_stock(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ReservationInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.reserve").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"warehouse_id":input.warehouse_id,"item_id":input.item_id,"reference_type":&input.reference_type,"reference_id":&input.reference_id,"quantity":&input.quantity});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.stock.reserve") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let active=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM warehouses w JOIN inventory_items i ON i.tenant_id=w.tenant_id WHERE w.tenant_id=$1 AND w.id=$2 AND i.id=$3 AND w.is_active AND i.is_active")
        .bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).fetch_one(&mut *tx).await;
    if !matches!(active, Ok(1)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "warehouse or item is inactive or unavailable",
        )
        .into_response();
    }
    let id = Uuid::new_v4();
    let r=sqlx::query("INSERT INTO stock_reservations(id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8)")
        .bind(id).bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).bind(input.reference_type).bind(input.reference_id).bind(&input.quantity).bind(p.user_id).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "reservation rejected: verify available stock and reference uniqueness",
        )
        .into_response();
    }
    let response = json!({"id":id,"status":"ACTIVE","quantity":input.quantity});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "stock.reserved",
        "stock_reservation",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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

async fn change_reservation(
    State(s): State<AppState>,
    h: HeaderMap,
    id: Uuid,
    action: &'static str,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(
        &h,
        &pool,
        if action == "release" {
            "inventory.stock.release"
        } else {
            "inventory.stock.consume"
        },
    )
    .await
    {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"reservation_id":id,"action":action});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(
        &p,
        if action == "release" {
            "inventory.stock.release"
        } else {
            "inventory.stock.consume"
        },
    ) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let status = if action == "release" {
        "RELEASED"
    } else {
        "CONSUMED"
    };
    let r=sqlx::query("UPDATE stock_reservations SET status=$3,updated_at=now() WHERE tenant_id=$1 AND id=$2 AND status='ACTIVE' RETURNING warehouse_id,item_id,quantity::text")
        .bind(p.tenant_id).bind(id).bind(status).fetch_optional(&mut *tx).await;
    let row = match r {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::CONFLICT, "active reservation not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::CONFLICT, "reservation transition failed")
                .into_response();
        }
    };
    if action == "consume" {
        let r=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'RESERVATION_CONSUMPTION','OUT',$5::numeric,$6)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(row.get::<Uuid,_>("warehouse_id")).bind(row.get::<Uuid,_>("item_id")).bind(row.get::<String,_>("quantity")).bind(p.user_id).execute(&mut *tx).await;
        if r.is_err() {
            return domain::error_response(
                StatusCode::CONFLICT,
                "reservation consumption rejected",
            )
            .into_response();
        }
    }
    let response = json!({"id":id,"status":status});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        if action == "release" {
            "stock.reservation_released"
        } else {
            "stock.reservation_consumed"
        },
        "stock_reservation",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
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
    Json(response).into_response()
}
async fn release_reservation(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    change_reservation(State(s), h, id, "release").await
}
async fn consume_reservation(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    change_reservation(State(s), h, id, "consume").await
}

async fn list_balances(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.stock.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT warehouse_id,item_id,quantity_on_hand::text,quantity_reserved::text,(quantity_on_hand-quantity_reserved)::text AS available FROM stock_balances WHERE tenant_id=$1 ORDER BY warehouse_id,item_id").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"item_id":r.get::<Uuid,_>("item_id"),"quantity_on_hand":r.get::<String,_>("quantity_on_hand"),"quantity_reserved":r.get::<String,_>("quantity_reserved"),"available":r.get::<String,_>("available")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}
async fn list_movements(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.stock.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT id,warehouse_id,item_id,movement_type,direction,quantity::text,occurred_at::text AS occurred_at FROM stock_movements WHERE tenant_id=$1 ORDER BY occurred_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"item_id":r.get::<Uuid,_>("item_id"),"movement_type":r.get::<String,_>("movement_type"),"direction":r.get::<String,_>("direction"),"quantity":r.get::<String,_>("quantity"),"occurred_at":r.get::<String,_>("occurred_at")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn list_cycle_counts(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows = sqlx::query(
        "SELECT id,warehouse_id,count_date,count_type,status,approved_by,approved_at,created_at::text AS created_at FROM inventory_cycle_counts WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(v) => Json(Value::Array(
            v.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id"),
                        "warehouse_id": r.get::<Uuid, _>("warehouse_id"),
                        "count_date": r.get::<String, _>("count_date"),
                        "count_type": r.get::<String, _>("count_type"),
                        "status": r.get::<String, _>("status"),
                        "approved_by": r.get::<Option<Uuid>, _>("approved_by"),
                        "approved_at": r.get::<Option<String>, _>("approved_at"),
                        "created_at": r.get::<String, _>("created_at"),
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn get_cycle_count(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let header = sqlx::query(
        "SELECT id,warehouse_id,count_date,count_type,status,approved_by,approved_at,created_at::text AS created_at FROM inventory_cycle_counts WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let header = match header {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "cycle count not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let lines = sqlx::query(
        "SELECT id,line_number,item_id,counted_quantity::text AS counted_quantity,system_quantity::text AS system_quantity,variance_quantity::text AS variance_quantity,variance_reason FROM inventory_cycle_count_lines WHERE tenant_id=$1 AND cycle_count_id=$2 ORDER BY line_number",
    )
    .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    match lines {
        Ok(v) => Json(json!({
            "id": header.get::<Uuid, _>("id"),
            "warehouse_id": header.get::<Uuid, _>("warehouse_id"),
            "count_date": header.get::<String, _>("count_date"),
            "count_type": header.get::<String, _>("count_type"),
            "status": header.get::<String, _>("status"),
            "approved_by": header.get::<Option<Uuid>, _>("approved_by"),
            "approved_at": header.get::<Option<String>, _>("approved_at"),
            "created_at": header.get::<String, _>("created_at"),
            "lines": v.iter().map(|r| json!({
                "id": r.get::<Uuid, _>("id"),
                "line_number": r.get::<i32, _>("line_number"),
                "item_id": r.get::<Uuid, _>("item_id"),
                "counted_quantity": r.get::<String, _>("counted_quantity"),
                "system_quantity": r.get::<String, _>("system_quantity"),
                "variance_quantity": r.get::<String, _>("variance_quantity"),
                "variance_reason": r.get::<String, _>("variance_reason"),
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn create_cycle_count(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<CycleCountInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let count_type = input.count_type.as_deref().unwrap_or("BLIND");
    if count_type != "BLIND" && count_type != "PHYSICAL" {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "count_type must be BLIND or PHYSICAL",
        )
        .into_response();
    }
    let body = json!({"warehouse_id":input.warehouse_id,"count_date":input.count_date,"count_type":count_type});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let id = Uuid::new_v4();
    let r = sqlx::query(
        "INSERT INTO inventory_cycle_counts(id,tenant_id,warehouse_id,count_date,count_type,status,created_by) VALUES($1,$2,$3,$4,$5,'SCHEDULED',$6)",
    )
    .bind(id).bind(p.tenant_id).bind(input.warehouse_id).bind(input.count_date.as_str()).bind(count_type).bind(p.user_id)
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cycle count violates tenant or uniqueness constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"warehouse_id":input.warehouse_id,"count_date":input.count_date,"count_type":count_type,"status":"SCHEDULED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory.cycle_count.created",
        "inventory_cycle_count",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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

/// Strict non-negative decimal string shape (no floats): digits with an
/// optional fractional part of at most 4 digits, matching NUMERIC(20, 4).
/// Zero is a valid counted quantity; exponent notation is rejected.
fn nonnegative_decimal(value: &str) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    parts.next().is_none()
        && !whole.is_empty()
        && whole.len() <= 16
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction
            .is_none_or(|f| !f.is_empty() && f.len() <= 4 && f.bytes().all(|b| b.is_ascii_digit()))
}

async fn add_cycle_count_line(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<CycleCountLineInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"cycle_count_id":id,"item_id":input.item_id,"counted_quantity":input.counted_quantity,"variance_reason":input.variance_reason});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let cc = sqlx::query(
        "SELECT status FROM inventory_cycle_counts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let cc = match cc {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "cycle count not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = cc.get::<String, _>("status");
    if status != "SCHEDULED" && status != "IN_PROGRESS" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cycle count is not open for line entries",
        )
        .into_response();
    }
    let line_id = Uuid::new_v4();
    let line_number = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(MAX(line_number), 0) + 1 FROM inventory_cycle_count_lines WHERE tenant_id=$1 AND cycle_count_id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_one(&mut *tx).await;
    let line_number = match line_number {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if !nonnegative_decimal(&input.counted_quantity) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "counted_quantity must be a non-negative decimal",
        )
        .into_response();
    }
    let r = sqlx::query(
        "INSERT INTO inventory_cycle_count_lines(id,tenant_id,cycle_count_id,line_number,item_id,counted_quantity,system_quantity,variance_quantity,variance_reason)
         SELECT $1,$2,$3,$4,$5,$6::numeric,(SELECT COALESCE(SUM(CASE WHEN direction='IN' THEN quantity ELSE -quantity END),0) FROM stock_movements WHERE tenant_id=$2 AND item_id=$5 AND warehouse_id=(SELECT warehouse_id FROM inventory_cycle_counts WHERE id=$3 AND tenant_id=$2)),$6::numeric - (SELECT COALESCE(SUM(CASE WHEN direction='IN' THEN quantity ELSE -quantity END),0) FROM stock_movements WHERE tenant_id=$2 AND item_id=$5 AND warehouse_id=(SELECT warehouse_id FROM inventory_cycle_counts WHERE id=$3 AND tenant_id=$2)),$7"
    )
    .bind(line_id).bind(p.tenant_id).bind(id).bind(line_number).bind(input.item_id).bind(&input.counted_quantity).bind(input.variance_reason.as_deref().unwrap_or(""))
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cycle count line violates constraints",
        )
        .into_response();
    }
    if status == "SCHEDULED" {
        // Mediated transition (ACL contract: runtime has no direct UPDATE on
        // inventory_cycle_counts).
        let mediated = sqlx::query_scalar("SELECT public.arima_cycle_count_start($1, $2)")
            .bind(p.tenant_id)
            .bind(id)
            .fetch_one(&mut *tx)
            .await;
        let changed: i32 = match mediated {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database unavailable",
                )
                .into_response();
            }
        };
        if changed != 1 {
            return domain::error_response(StatusCode::CONFLICT, "cycle count transition failed")
                .into_response();
        }
    }
    let response = json!({"id":line_id,"line_number":line_number,"item_id":input.item_id,"counted_quantity":input.counted_quantity});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory.cycle_count.line_added",
        "inventory_cycle_count_line",
        line_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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

async fn post_cycle_count(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.post").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"action":"post_cycle_count","id":id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.post") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let cc = sqlx::query(
        "SELECT status,warehouse_id FROM inventory_cycle_counts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let cc = match cc {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "cycle count not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = cc.get::<String, _>("status");
    if status != "COMPLETED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cycle count must be COMPLETED before posting",
        )
        .into_response();
    }
    let warehouse_id = cc.get::<Uuid, _>("warehouse_id");
    let lines = sqlx::query(
        "SELECT item_id,variance_quantity,SIGN(variance_quantity)::int AS variance_sign FROM inventory_cycle_count_lines WHERE tenant_id=$1 AND cycle_count_id=$2 AND variance_quantity <> 0",
    )
    .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    let lines = match lines {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    for line in &lines {
        let item_id = line.get::<Uuid, _>("item_id");
        let variance = line.get::<String, _>("variance_quantity");
        // Sign and magnitude come from the authoritative NUMERIC column:
        // SIGN() in SQL plus the rendered decimal text, which is exact for
        // NUMERIC(20, 4). The previous f64 parse/abs round-trip was a
        // precision hazard on stock quantities (and `unwrap_or(0.0)` could
        // silently skip a line).
        let variance_sign: i32 = line.get("variance_sign");
        if variance_sign == 0 {
            continue;
        }
        let movement_type = if variance_sign > 0 {
            "ADJUSTMENT_IN"
        } else {
            "ADJUSTMENT_OUT"
        };
        let direction = if variance_sign > 0 { "IN" } else { "OUT" };
        let qty = if variance_sign > 0 {
            variance.clone()
        } else {
            variance.trim_start_matches('-').to_string()
        };
        let r = sqlx::query(
            "INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by)
             VALUES($1,$2,$3,$4,$5,$6,$7::numeric,'CYCLE_COUNT',$8,$9)",
        )
        .bind(Uuid::new_v4()).bind(p.tenant_id).bind(warehouse_id).bind(item_id)
        .bind(movement_type).bind(direction).bind(&qty).bind(id.to_string()).bind(p.user_id)
        .execute(&mut *tx).await;
        if r.is_err() {
            return domain::error_response(
                StatusCode::CONFLICT,
                "cycle count adjustment rejected: insufficient stock for outbound variance",
            )
            .into_response();
        }
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on
    // inventory_cycle_counts).
    let mediated = sqlx::query_scalar("SELECT public.arima_cycle_count_approve($1, $2, $3)")
        .bind(p.tenant_id)
        .bind(id)
        .bind(p.user_id)
        .fetch_one(&mut *tx)
        .await;
    let changed: i32 = match mediated {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if changed != 1 {
        return domain::error_response(StatusCode::CONFLICT, "cycle count transition failed")
            .into_response();
    }
    let response = json!({"id":id,"status":"APPROVED","adjusted_lines":lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory.cycle_count.posted",
        "inventory_cycle_count",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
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
    (StatusCode::OK, Json(response)).into_response()
}

async fn approve_cycle_count(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.approve").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"action":"approve_cycle_count","id":id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.approve") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let cc = sqlx::query(
        "SELECT status FROM inventory_cycle_counts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let cc = match cc {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "cycle count not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = cc.get::<String, _>("status");
    if status != "COMPLETED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cycle count must be COMPLETED before approval",
        )
        .into_response();
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on
    // inventory_cycle_counts).
    let mediated = sqlx::query_scalar("SELECT public.arima_cycle_count_approve($1, $2, $3)")
        .bind(p.tenant_id)
        .bind(id)
        .bind(p.user_id)
        .fetch_one(&mut *tx)
        .await;
    let changed: i32 = match mediated {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if changed != 1 {
        return domain::error_response(StatusCode::CONFLICT, "cycle count transition failed")
            .into_response();
    }
    let response = json!({"id":id,"status":"APPROVED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory.cycle_count.approved",
        "inventory_cycle_count",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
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
    (StatusCode::OK, Json(response)).into_response()
}

async fn reject_cycle_count(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.cycle_counts.reject").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"action":"reject_cycle_count","id":id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "inventory.cycle_counts.reject") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let cc = sqlx::query(
        "SELECT status FROM inventory_cycle_counts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let cc = match cc {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "cycle count not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = cc.get::<String, _>("status");
    if status == "APPROVED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "approved cycle count cannot be rejected",
        )
        .into_response();
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on
    // inventory_cycle_counts).
    let mediated = sqlx::query_scalar("SELECT public.arima_cycle_count_reject($1, $2)")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await;
    let changed: i32 = match mediated {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if changed != 1 {
        return domain::error_response(StatusCode::CONFLICT, "cycle count transition failed")
            .into_response();
    }
    let response = json!({"id":id,"status":"REJECTED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "inventory.cycle_count.rejected",
        "inventory_cycle_count",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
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
    (StatusCode::OK, Json(response)).into_response()
}

async fn reconcile_stock_balances(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let principal = match domain::authorize(&h, &pool, "inventory.stock.read").await {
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
    if let Err(status) = domain::authorize_principal(&principal, "inventory.stock.read") {
        return domain::error_response(status, "authorization failed").into_response();
    }
    let rows = sqlx::query(
        "WITH movement_totals AS (
            SELECT tenant_id,warehouse_id,item_id,
                   SUM(CASE WHEN direction='IN' THEN quantity ELSE -quantity END) AS on_hand
            FROM stock_movements WHERE tenant_id=$1
            GROUP BY tenant_id,warehouse_id,item_id
        ), reservation_totals AS (
            SELECT tenant_id,warehouse_id,item_id,
                   SUM(quantity) FILTER (WHERE status='ACTIVE') AS reserved
            FROM stock_reservations WHERE tenant_id=$1
            GROUP BY tenant_id,warehouse_id,item_id
        ), balance_keys AS (
            SELECT tenant_id,warehouse_id,item_id FROM stock_balances WHERE tenant_id=$1
            UNION
            SELECT tenant_id,warehouse_id,item_id FROM movement_totals
            UNION
            SELECT tenant_id,warehouse_id,item_id FROM reservation_totals
        )
        SELECT k.warehouse_id,k.item_id,
               COALESCE(b.quantity_on_hand,0)::text AS balance_on_hand,
               COALESCE(m.on_hand,0)::text AS ledger_on_hand,
               COALESCE(b.quantity_reserved,0)::text AS balance_reserved,
               COALESCE(r.reserved,0)::text AS active_reserved
        FROM balance_keys k
        LEFT JOIN stock_balances b USING (tenant_id,warehouse_id,item_id)
        LEFT JOIN movement_totals m USING (tenant_id,warehouse_id,item_id)
        LEFT JOIN reservation_totals r USING (tenant_id,warehouse_id,item_id)
        WHERE COALESCE(b.quantity_on_hand,0) <> COALESCE(m.on_hand,0)
           OR COALESCE(b.quantity_reserved,0) <> COALESCE(r.reserved,0)
        ORDER BY k.warehouse_id,k.item_id",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => {
            let discrepancies = rows
                .iter()
                .map(|row| {
                    json!({
                        "warehouse_id": row.get::<Uuid, _>("warehouse_id"),
                        "item_id": row.get::<Uuid, _>("item_id"),
                        "balance_on_hand": row.get::<String, _>("balance_on_hand"),
                        "ledger_on_hand": row.get::<String, _>("ledger_on_hand"),
                        "balance_reserved": row.get::<String, _>("balance_reserved"),
                        "active_reserved": row.get::<String, _>("active_reserved")
                    })
                })
                .collect::<Vec<_>>();
            Json(json!({
                "status": if discrepancies.is_empty() { "RECONCILED" } else { "DRIFT_DETECTED" },
                "discrepancy_count": discrepancies.len(),
                "discrepancies": discrepancies
            }))
            .into_response()
        }
        Err(_) => domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "stock reconciliation query failed",
        )
        .into_response(),
    }
}

async fn repair_stock_balances(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<StockRepairInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&h, &pool, "inventory.stock.reconcile").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let Some(reason) = repair_reason(&input.reason) else {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "repair reason is required and must be at most 500 characters",
        );
    };
    let request = json!({"action":"repair_stock_reconciliation","reason":reason});
    let mut tx = match pool.begin().await {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .is_err()
        || domain::set_tenant(&mut tx, principal.tenant_id)
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "database transaction could not be initialized",
        );
    }
    let p = match domain::authorize_principal(&principal, "inventory.stock.reconcile") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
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
    let rows = sqlx::query(
        "SELECT out_warehouse_id AS warehouse_id,
                out_item_id AS item_id,
                out_previous_on_hand::text AS previous_on_hand,
                out_ledger_on_hand::text AS ledger_on_hand,
                out_previous_reserved::text AS previous_reserved,
                out_active_reserved::text AS active_reserved
         FROM public.arima_repair_stock_balances($1)",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    let rows = match rows {
        Ok(v) => v,
        Err(err) => {
            return match &err {
                sqlx::Error::Database(db)
                    if matches!(db.code().as_deref(), Some("40001" | "40P01")) =>
                {
                    domain::error_response(
                        StatusCode::CONFLICT,
                        "concurrent stock change detected; retry stock reconciliation repair",
                    )
                }
                sqlx::Error::Database(db)
                    if matches!(db.code().as_deref(), Some("23503" | "23505" | "23514")) =>
                {
                    domain::error_response(
                        StatusCode::CONFLICT,
                        "stock projection repair would violate stock constraints; reconcile reservations or source movements first",
                    )
                }
                _ => domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "stock projection repair failed",
                ),
            };
        }
    };
    let repair_id = Uuid::new_v4();
    let mut repaired = Vec::new();
    for row in &rows {
        repaired.push(json!({
            "warehouse_id": row.get::<Uuid, _>("warehouse_id"),
            "item_id": row.get::<Uuid, _>("item_id"),
            "previous_on_hand": row.get::<String, _>("previous_on_hand"),
            "ledger_on_hand": row.get::<String, _>("ledger_on_hand"),
            "previous_reserved": row.get::<String, _>("previous_reserved"),
            "active_reserved": row.get::<String, _>("active_reserved")
        }));
    }
    let repaired_count = repaired.len();
    let status = if repaired_count == 0 {
        "RECONCILED"
    } else {
        "REPAIRED"
    };
    let body = json!({
        "repair_id": repair_id,
        "status": status,
        "repaired_count": repaired_count,
        "repaired": repaired
    });
    let audit_result = if repaired_count == 0 {
        Ok(())
    } else {
        domain::audit(
            &mut tx,
            p.tenant_id,
            p.user_id,
            "stock_reconciliation.repaired",
            "stock_reconciliation",
            repair_id,
            json!({"reason": reason, "result": body.clone()}),
        )
        .await
    };
    if audit_result.is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if let Err(err) = tx.commit().await {
        return if matches!(
            &err,
            sqlx::Error::Database(db)
                if matches!(db.code().as_deref(), Some("40001" | "40P01"))
        ) {
            domain::error_response(
                StatusCode::CONFLICT,
                "concurrent stock change detected; retry stock reconciliation repair",
            )
        } else {
            domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "stock reconciliation repair commit failed",
            )
        };
    }
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;
    use sqlx::postgres::PgPoolOptions;
    use std::env;

    async fn attempt_issue(
        pool: PgPool,
        tenant: Uuid,
        warehouse: Uuid,
        item: Uuid,
        user: Uuid,
        movement_id: Uuid,
    ) -> bool {
        let Ok(mut tx) = pool.begin().await else {
            return false;
        };
        if sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return false;
        }
        let inserted=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'ISSUE','OUT',7,$5)")
            .bind(movement_id).bind(tenant).bind(warehouse).bind(item).bind(user)
            .execute(&mut *tx).await;
        if inserted.is_err() {
            return false;
        }
        tx.commit().await.is_ok()
    }

    #[tokio::test]
    async fn concurrent_stock_issues_cannot_oversell() {
        let url = env::var("ARIMA_DB_ADMIN_URL")
            .expect("Rust CI must provide isolated admin database URL");
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .expect("isolated PostgreSQL must be available");
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();
        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Rust concurrency test',$2)")
            .bind(tenant)
            .bind(format!("rust-concurrency-{tenant}"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO users(id,tenant_id,email,password_hash,display_name) VALUES($1,$2,$3,'test-only','Rust test')")
            .bind(user).bind(tenant).bind(format!("{user}@example.test")).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,'MAIN','Main')")
            .bind(warehouse)
            .bind(tenant)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,'SKU-1','Item','EA')")
            .bind(item).bind(tenant).execute(&pool).await.unwrap();
        let mut seed = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *seed)
            .await
            .unwrap();
        sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'RECEIPT','IN',10,$5)")
            .bind(Uuid::new_v4()).bind(tenant).bind(warehouse).bind(item).bind(user).execute(&mut *seed).await.unwrap();
        seed.commit().await.unwrap();

        let (first, second) = tokio::join!(
            attempt_issue(pool.clone(), tenant, warehouse, item, user, Uuid::new_v4()),
            attempt_issue(pool.clone(), tenant, warehouse, item, user, Uuid::new_v4())
        );
        assert_ne!(first, second, "exactly one concurrent issue must succeed");
        let remaining=sqlx::query_scalar::<_,String>("SELECT quantity_on_hand::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3")
            .bind(tenant).bind(warehouse).bind(item).fetch_one(&pool).await.unwrap();
        assert_eq!(remaining, "3.0000");
    }

    #[tokio::test]
    async fn reservation_lifecycle_is_tenant_scoped_and_updates_balance_with_runtime_role() {
        let admin_url =
            env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
        let runtime_url = env::var("RUST_DATABASE_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .expect("non-owner runtime database URL is required");
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect(&admin_url)
            .await
            .expect("connect as isolated fixture administrator");
        let runtime = PgPoolOptions::new()
            .max_connections(4)
            .connect(&runtime_url)
            .await
            .expect("connect as non-owner runtime role");

        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();
        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        let first_reservation = Uuid::new_v4();
        let second_reservation = Uuid::new_v4();

        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Reservation lifecycle test',$2)")
            .bind(tenant)
            .bind(format!("reservation-lifecycle-{tenant}"))
            .execute(&admin)
            .await
            .expect("create isolated tenant");
        sqlx::query("INSERT INTO users(id,tenant_id,email,password_hash,display_name) VALUES($1,$2,$3,'test-only','Reservation test')")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .execute(&admin)
            .await
            .expect("create reservation actor");
        sqlx::query("INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,'RESERVE','Reservation warehouse')")
            .bind(warehouse)
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("create warehouse");
        sqlx::query("INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Reservation item','EA')")
            .bind(item)
            .bind(tenant)
            .bind(format!("RES-{item}"))
            .execute(&admin)
            .await
            .expect("create item");

        let mut seed = admin.begin().await.expect("begin stock seed transaction");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *seed)
            .await
            .expect("set fixture tenant context");
        sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'RECEIPT','IN',10,$5)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(warehouse)
            .bind(item)
            .bind(user)
            .execute(&mut *seed)
            .await
            .expect("seed ten units of stock");
        seed.commit().await.expect("commit stock seed");

        let mut reserve = runtime.begin().await.expect("begin runtime reservation");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *reserve)
            .await
            .expect("set runtime tenant context");
        sqlx::query("INSERT INTO stock_reservations(id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,status,created_by) VALUES($1,$2,$3,$4,'QUALIFICATION',$5,4,'ACTIVE',$6)")
            .bind(first_reservation)
            .bind(tenant)
            .bind(warehouse)
            .bind(item)
            .bind(format!("reserve-{first_reservation}"))
            .bind(user)
            .execute(&mut *reserve)
            .await
            .expect("runtime role creates active reservation");
        let reserved: String = sqlx::query_scalar(
            "SELECT quantity_reserved::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&mut *reserve)
        .await
        .expect("read trigger-maintained reserved balance");
        assert_eq!(reserved, "4.0000");
        reserve.commit().await.expect("commit active reservation");

        let mut release = runtime.begin().await.expect("begin reservation release");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *release)
            .await
            .expect("set release tenant context");
        sqlx::query("UPDATE stock_reservations SET status='RELEASED',updated_at=now() WHERE tenant_id=$1 AND id=$2")
            .bind(tenant)
            .bind(first_reservation)
            .execute(&mut *release)
            .await
            .expect("release active reservation");
        let reserved: String = sqlx::query_scalar(
            "SELECT quantity_reserved::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&mut *release)
        .await
        .expect("read released balance");
        assert_eq!(reserved, "0.0000");
        release.commit().await.expect("commit reservation release");

        let mut consume = runtime
            .begin()
            .await
            .expect("begin reservation consumption");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *consume)
            .await
            .expect("set consumption tenant context");
        sqlx::query("INSERT INTO stock_reservations(id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,status,created_by) VALUES($1,$2,$3,$4,'QUALIFICATION',$5,3,'ACTIVE',$6)")
            .bind(second_reservation)
            .bind(tenant)
            .bind(warehouse)
            .bind(item)
            .bind(format!("consume-{second_reservation}"))
            .bind(user)
            .execute(&mut *consume)
            .await
            .expect("create second active reservation");
        sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'RESERVATION_CONSUMPTION','OUT',3,$5)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(warehouse)
            .bind(item)
            .bind(user)
            .execute(&mut *consume)
            .await
            .expect("write reservation-consumption stock movement");
        sqlx::query("UPDATE stock_reservations SET status='CONSUMED',updated_at=now() WHERE tenant_id=$1 AND id=$2")
            .bind(tenant)
            .bind(second_reservation)
            .execute(&mut *consume)
            .await
            .expect("consume active reservation");
        let reserved: String = sqlx::query_scalar(
            "SELECT quantity_reserved::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&mut *consume)
        .await
        .expect("read consumed balance");
        assert_eq!(reserved, "0.0000");
        let visible_other_tenants: i64 =
            sqlx::query_scalar("SELECT count(*) FROM stock_reservations WHERE tenant_id <> $1")
                .bind(tenant)
                .fetch_one(&mut *consume)
                .await
                .expect("verify RLS hides other tenants");
        assert_eq!(visible_other_tenants, 0);
        consume
            .commit()
            .await
            .expect("commit reservation consumption");

        let mut invalid = runtime.begin().await.expect("begin invalid transition");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *invalid)
            .await
            .expect("set invalid-transition tenant context");
        let invalid_transition = sqlx::query(
            "UPDATE stock_reservations SET status='ACTIVE',updated_at=now() WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(first_reservation)
        .execute(&mut *invalid)
        .await;
        assert!(
            invalid_transition.is_err(),
            "released reservations cannot be reactivated"
        );
        invalid
            .rollback()
            .await
            .expect("rollback invalid transition");

        let mut over_reserve = runtime.begin().await.expect("begin over-reservation");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *over_reserve)
            .await
            .expect("set over-reservation tenant context");
        let rejected = sqlx::query("INSERT INTO stock_reservations(id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,status,created_by) VALUES($1,$2,$3,$4,'QUALIFICATION',$5,11,'ACTIVE',$6)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(warehouse)
            .bind(item)
            .bind(format!("over-{tenant}"))
            .bind(user)
            .execute(&mut *over_reserve)
            .await;
        assert!(rejected.is_err(), "reservation cannot exceed on-hand stock");
        over_reserve
            .rollback()
            .await
            .expect("rollback over-reservation");

        let mut final_check = runtime.begin().await.expect("begin final RLS check");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *final_check)
            .await
            .expect("set final tenant context");
        let final_balances = sqlx::query(
            "SELECT quantity_on_hand::text, quantity_reserved::text FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&mut *final_check)
        .await
        .expect("read final balances under RLS");
        assert_eq!(
            final_balances.get::<String, _>("quantity_on_hand"),
            "7.0000"
        );
        assert_eq!(
            final_balances.get::<String, _>("quantity_reserved"),
            "0.0000"
        );
        final_check.commit().await.expect("commit final RLS check");
        admin.close().await;
        runtime.close().await;
    }
}

#[cfg(test)]
mod idempotency_key_tests {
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

#[cfg(test)]
mod nonnegative_decimal_tests {
    use super::nonnegative_decimal;

    #[test]
    fn accepts_non_negative_decimals() {
        for value in [
            "0",
            "1",
            "1.5",
            "12.3400",
            "0.0000",
            "9999999999999999",
            "0.5",
        ] {
            assert!(
                nonnegative_decimal(value),
                "expected {value} to be accepted"
            );
        }
    }

    #[test]
    fn rejects_invalid_shapes() {
        for value in [
            "",
            "-1",
            "+1",
            "1.2.3",
            "abc",
            "1e5",
            "1.12345",
            "1.",
            ".5",
            "100000000000000000",
            "-0",
            "1 2",
        ] {
            assert!(
                !nonnegative_decimal(value),
                "expected {value} to be rejected"
            );
        }
    }
}

#[cfg(test)]
mod reconciliation_repair_tests {
    use super::{repair_reason, routes};
    use crate::{
        AppState,
        test_support::{connect_pools, seed_identity, seed_stock_receipt, send_json},
    };
    use axum::http::StatusCode;
    use axum::{Router, http::Method};
    use serde_json::json;
    use sqlx::Row;
    use uuid::Uuid;

    #[test]
    fn repair_reason_is_trimmed_and_bounded() {
        assert_eq!(
            repair_reason("  projection drift after manual update  "),
            Some("projection drift after manual update")
        );
        assert_eq!(repair_reason("   "), None);
        assert_eq!(repair_reason(&"x".repeat(500)).map(str::len), Some(500));
        assert_eq!(repair_reason(&"x".repeat(501)), None);
    }

    #[tokio::test]
    async fn repair_workflow_restores_balances_and_replays_idempotently() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "stock-repair",
            &["inventory.stock.read", "inventory.stock.reconcile"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Repair warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(warehouse.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed repair warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Repair item','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-R-{item}"))
        .execute(&admin)
        .await
        .expect("seed repair item");
        seed_stock_receipt(&admin, tenant, warehouse, item, user, "10").await;

        let mut seed = admin.begin().await.expect("begin reservation seed");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *seed)
            .await
            .expect("set tenant context for reservation seed");
        let reservation_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO stock_reservations
             (id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,created_by)
             VALUES($1,$2,$3,$4,'TEST',$5,4,$6)",
        )
        .bind(reservation_id)
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .bind(format!("reservation-{reservation_id}"))
        .bind(user)
        .execute(&mut *seed)
        .await
        .expect("seed active reservation");
        sqlx::query(
            "UPDATE stock_balances SET quantity_on_hand=99, quantity_reserved=0
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .execute(&mut *seed)
        .await
        .expect("create stock projection drift");
        seed.commit().await.expect("commit stock repair fixture");

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let (check_status, check) = send_json(
            &app,
            Method::GET,
            "/inventory/stock/reconciliation",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(check_status, StatusCode::OK);
        assert_eq!(check["status"], "DRIFT_DETECTED");
        assert_eq!(check["discrepancy_count"], 1);

        let payload = json!({"reason":"restore projection after manual corruption"});
        let (repair_status, repaired) = send_json(
            &app,
            Method::POST,
            "/inventory/stock/reconciliation/repair",
            &token,
            Some("stock-repair-001"),
            Some(payload.clone()),
        )
        .await;
        assert_eq!(repair_status, StatusCode::OK);
        assert_eq!(repaired["status"], "REPAIRED");
        assert_eq!(repaired["repaired_count"], 1);
        assert_eq!(repaired["repaired"][0]["warehouse_id"], json!(warehouse));
        assert_eq!(repaired["repaired"][0]["item_id"], json!(item));
        assert_eq!(repaired["repaired"][0]["previous_on_hand"], "99.0000");
        assert_eq!(repaired["repaired"][0]["ledger_on_hand"], "10.0000");
        assert_eq!(repaired["repaired"][0]["previous_reserved"], "0.0000");
        assert_eq!(repaired["repaired"][0]["active_reserved"], "4.0000");
        let repair_id = repaired["repair_id"]
            .as_str()
            .expect("repair id must be returned")
            .to_owned();

        let balance = sqlx::query(
            "SELECT quantity_on_hand::text AS on_hand, quantity_reserved::text AS reserved
             FROM stock_balances WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read repaired stock balance");
        assert_eq!(balance.get::<String, _>("on_hand"), "10.0000");
        assert_eq!(balance.get::<String, _>("reserved"), "4.0000");

        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='stock_reconciliation.repaired' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&repair_id)
        .fetch_one(&admin)
        .await
        .expect("count stock repair audit rows");
        assert_eq!(audit_count, 1);

        let (replay_status, replayed) = send_json(
            &app,
            Method::POST,
            "/inventory/stock/reconciliation/repair",
            &token,
            Some("stock-repair-001"),
            Some(payload.clone()),
        )
        .await;
        assert_eq!(replay_status, StatusCode::OK);
        assert_eq!(replayed["repair_id"], repaired["repair_id"]);
        assert_eq!(replayed["repaired_count"], 1);

        let (conflict_status, _) = send_json(
            &app,
            Method::POST,
            "/inventory/stock/reconciliation/repair",
            &token,
            Some("stock-repair-001"),
            Some(json!({"reason":"a different repair request"})),
        )
        .await;
        assert_eq!(conflict_status, StatusCode::CONFLICT);

        let (clean_status, clean) = send_json(
            &app,
            Method::POST,
            "/inventory/stock/reconciliation/repair",
            &token,
            Some("stock-repair-002"),
            Some(payload),
        )
        .await;
        assert_eq!(clean_status, StatusCode::OK);
        assert_eq!(clean["status"], "RECONCILED");
        assert_eq!(clean["repaired_count"], 0);

        let denied = seed_identity(&admin, "stock-repair-denied", &["inventory.stock.read"]).await;
        let (denied_status, _) = send_json(
            &app,
            Method::POST,
            "/inventory/stock/reconciliation/repair",
            &denied.token,
            Some("stock-repair-denied-001"),
            Some(json!({"reason":"must be denied"})),
        )
        .await;
        assert_eq!(denied_status, StatusCode::FORBIDDEN);
        denied.finish().await;
        identity.finish().await;
    }
}

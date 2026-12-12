use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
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

fn error(status: StatusCode, detail: &'static str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"detail":detail})))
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
        .route("/inventory/stock/movements", get(list_movements))
}

async fn list_warehouses(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.warehouses.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.warehouses.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let rows = sqlx::query(
        "SELECT id,code,name,location,is_active FROM warehouses WHERE tenant_id=$1 ORDER BY code",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"location":r.get::<String,_>("location"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_warehouse(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<WarehouseInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.warehouses.create").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"code":&input.code,"name":&input.name,"location":&input.location});
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.warehouses.create").await
    {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
        return error(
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

async fn list_items(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.items.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.items.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT id,sku,name,base_uom,reorder_point::text,safety_stock::text,is_active FROM inventory_items WHERE tenant_id=$1 ORDER BY sku").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"sku":r.get::<String,_>("sku"),"name":r.get::<String,_>("name"),"base_uom":r.get::<String,_>("base_uom"),"reorder_point":r.get::<String,_>("reorder_point"),"safety_stock":r.get::<String,_>("safety_stock"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_item(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ItemInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.items.create").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"sku":&input.sku,"name":&input.name,"base_uom":&input.base_uom,"reorder_point":&input.reorder_point,"safety_stock":&input.safety_stock});
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.items.create").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let id = Uuid::new_v4();
    let r=sqlx::query("INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom,reorder_point,safety_stock) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)")
        .bind(id).bind(p.tenant_id).bind(input.sku.trim()).bind(input.name.trim()).bind(input.base_uom.trim()).bind(input.reorder_point.as_deref().unwrap_or("0")).bind(input.safety_stock.as_deref().unwrap_or("0")).execute(&mut *tx).await;
    if r.is_err() {
        return error(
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

async fn movement(
    State(s): State<AppState>,
    h: HeaderMap,
    input: MovementInput,
    kind: &'static str,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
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
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"warehouse_id":input.warehouse_id,"item_id":input.item_id,"quantity":&input.quantity,"unit_cost":&input.unit_cost,"source_type":&input.source_type,"source_id":&input.source_id,"kind":kind});
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(
        &h,
        &mut tx,
        if kind == "RECEIPT" {
            "inventory.stock.receive"
        } else {
            "inventory.stock.issue"
        },
    )
    .await
    {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let id = Uuid::new_v4();
    let active=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM warehouses w JOIN inventory_items i ON i.tenant_id=w.tenant_id WHERE w.tenant_id=$1 AND w.id=$2 AND i.id=$3 AND w.is_active AND i.is_active")
        .bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).fetch_one(&mut *tx).await;
    if !matches!(active, Ok(1)) {
        return error(
            StatusCode::CONFLICT,
            "warehouse or item is inactive or unavailable",
        )
        .into_response();
    }
    let (movement, direction) = if kind == "RECEIPT" {
        ("RECEIPT", "IN")
    } else {
        ("ISSUE", "OUT")
    };
    let r=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,unit_cost,source_type,source_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9,$10,$11)")
        .bind(id).bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).bind(movement).bind(direction).bind(&input.quantity).bind(input.unit_cost.as_deref()).bind(input.source_type.as_deref()).bind(input.source_id.as_deref()).bind(p.user_id).execute(&mut *tx).await;
    if r.is_err() {
        return error(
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
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.reserve").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"warehouse_id":input.warehouse_id,"item_id":input.item_id,"reference_type":&input.reference_type,"reference_id":&input.reference_id,"quantity":&input.quantity});
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.stock.reserve").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let active=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM warehouses w JOIN inventory_items i ON i.tenant_id=w.tenant_id WHERE w.tenant_id=$1 AND w.id=$2 AND i.id=$3 AND w.is_active AND i.is_active")
        .bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).fetch_one(&mut *tx).await;
    if !matches!(active, Ok(1)) {
        return error(
            StatusCode::CONFLICT,
            "warehouse or item is inactive or unavailable",
        )
        .into_response();
    }
    let id = Uuid::new_v4();
    let r=sqlx::query("INSERT INTO stock_reservations(id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8)")
        .bind(id).bind(p.tenant_id).bind(input.warehouse_id).bind(input.item_id).bind(input.reference_type).bind(input.reference_id).bind(&input.quantity).bind(p.user_id).execute(&mut *tx).await;
    if r.is_err() {
        return error(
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

async fn change_reservation(
    State(s): State<AppState>,
    h: HeaderMap,
    id: Uuid,
    action: &'static str,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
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
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"reservation_id":id,"action":action});
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(
        &h,
        &mut tx,
        if action == "release" {
            "inventory.stock.release"
        } else {
            "inventory.stock.consume"
        },
    )
    .await
    {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &body).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(b),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
            return error(StatusCode::CONFLICT, "active reservation not found").into_response();
        }
        Err(_) => {
            return error(StatusCode::CONFLICT, "reservation transition failed").into_response();
        }
    };
    if action == "consume" {
        let r=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,created_by) VALUES($1,$2,$3,$4,'RESERVATION_CONSUMPTION','OUT',$5::numeric,$6)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(row.get::<Uuid,_>("warehouse_id")).bind(row.get::<Uuid,_>("item_id")).bind(row.get::<String,_>("quantity")).bind(p.user_id).execute(&mut *tx).await;
        if r.is_err() {
            return error(StatusCode::CONFLICT, "reservation consumption rejected").into_response();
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
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT warehouse_id,item_id,quantity_on_hand::text,quantity_reserved::text,(quantity_on_hand-quantity_reserved)::text AS available FROM stock_balances WHERE tenant_id=$1 ORDER BY warehouse_id,item_id").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"item_id":r.get::<Uuid,_>("item_id"),"quantity_on_hand":r.get::<String,_>("quantity_on_hand"),"quantity_reserved":r.get::<String,_>("quantity_reserved"),"available":r.get::<String,_>("available")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}
async fn list_movements(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let p = match domain::authorize(&h, &pool, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "inventory.stock.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed").into_response(),
    };
    let rows=sqlx::query("SELECT id,warehouse_id,item_id,movement_type,direction,quantity::text,occurred_at::text AS occurred_at FROM stock_movements WHERE tenant_id=$1 ORDER BY occurred_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(v)=>Json(Value::Array(v.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"item_id":r.get::<Uuid,_>("item_id"),"movement_type":r.get::<String,_>("movement_type"),"direction":r.get::<String,_>("direction"),"quantity":r.get::<String,_>("quantity"),"occurred_at":r.get::<String,_>("occurred_at")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn reconcile_stock_balances(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
    };
    let principal = match domain::authorize(&h, &pool, "inventory.stock.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed").into_response(),
    };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable").into_response(),
    };
    if let Err(status) = domain::authorize_in_transaction(&h, &mut tx, "inventory.stock.read").await
    {
        return error(status, "authorization failed").into_response();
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
        Err(_) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "stock reconciliation query failed",
        )
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

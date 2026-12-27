use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
struct BranchInput {
    code: String,
    name: String,
    address: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
struct UomInput {
    code: String,
    name: String,
    dimension: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct ConversionInput {
    item_id: Uuid,
    from_uom_id: Uuid,
    to_uom_id: Uuid,
    factor: String,
}
fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}
fn positive(v: &str) -> bool {
    let mut p = v.split('.');
    let w = p.next().unwrap_or_default();
    let f = p.next();
    p.next().is_none()
        && !w.is_empty()
        && w.len() <= 12
        && w.bytes().all(|b| b.is_ascii_digit())
        && f.is_none_or(|x| !x.is_empty() && x.len() <= 8 && x.bytes().all(|b| b.is_ascii_digit()))
        && (w.bytes().any(|b| b != b'0') || f.is_some_and(|x| x.bytes().any(|b| b != b'0')))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/organization/branches",
            get(list_branches).post(create_branch),
        )
        .route(
            "/organization/branches/{branch_id}/warehouses/{warehouse_id}",
            axum::routing::post(assign_warehouse),
        )
        .route("/inventory/uom", get(list_uom).post(create_uom))
        .route(
            "/inventory/uom/conversions",
            get(list_conversions).post(create_conversion),
        )
}
async fn list_branches(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "organization.branches.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "organization.branches.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT b.id,b.code,b.name,b.address,b.is_active,COALESCE((SELECT jsonb_agg(bw.warehouse_id) FROM branch_warehouses bw WHERE bw.tenant_id=b.tenant_id AND bw.branch_id=b.id),'[]'::jsonb) warehouse_ids FROM branches b WHERE b.tenant_id=$1 ORDER BY b.code LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"address":r.get::<String,_>("address"),"is_active":r.get::<bool,_>("is_active"),"warehouse_ids":r.get::<Value,_>("warehouse_ids")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_branch(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<BranchInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "organization.branches.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    if i.code.trim().is_empty()
        || i.code.len() > 40
        || i.name.trim().is_empty()
        || i.name.len() > 160
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "branch code and name are required",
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
    let p = match domain::authorize_principal(&p, "organization.branches.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO branches(id,tenant_id,code,name,address) VALUES($1,$2,$3,$4,$5)")
        .bind(id)
        .bind(p.tenant_id)
        .bind(i.code.trim())
        .bind(i.name.trim())
        .bind(i.address.as_deref().unwrap_or(""))
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "branch code already exists or fields are invalid",
        );
    }
    let b = json!({"id":id,"code":i.code.trim(),"name":i.name.trim()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "branch.created",
        "branch",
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
async fn assign_warehouse(
    State(s): State<AppState>,
    h: HeaderMap,
    Path((branch_id, warehouse_id)): Path<(Uuid, Uuid)>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "organization.branches.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "organization.branches.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"branch_id":branch_id,"warehouse_id":warehouse_id});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let ok=sqlx::query("SELECT (SELECT is_active FROM branches WHERE tenant_id=$1 AND id=$2) AND (SELECT is_active FROM warehouses WHERE tenant_id=$1 AND id=$3)").bind(p.tenant_id).bind(branch_id).bind(warehouse_id).fetch_one(&mut *tx).await;
    if ok.map_or(true, |r| !r.get::<Option<bool>, _>(0).unwrap_or(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active branch and warehouse are required",
        );
    }
    if sqlx::query(
        "INSERT INTO branch_warehouses(id,tenant_id,branch_id,warehouse_id) VALUES($1,$2,$3,$4)",
    )
    .bind(Uuid::new_v4())
    .bind(p.tenant_id)
    .bind(branch_id)
    .bind(warehouse_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "warehouse is already assigned or reference is invalid",
        );
    }
    let b = json!({"branch_id":branch_id,"warehouse_id":warehouse_id,"assigned":true});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "branch.warehouse_assigned",
        "branch",
        branch_id,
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
async fn list_uom(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "inventory.uom.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "inventory.uom.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,code,name,dimension,is_active FROM units_of_measure WHERE tenant_id=$1 ORDER BY code").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"dimension":r.get::<String,_>("dimension"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_uom(State(s): State<AppState>, h: HeaderMap, Json(i): Json<UomInput>) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "inventory.uom.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let dims = ["COUNT", "MASS", "VOLUME", "LENGTH", "AREA", "TIME"];
    if i.code.trim().is_empty()
        || i.code.len() > 12
        || i.name.trim().is_empty()
        || !dims.contains(&i.dimension.as_str())
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "valid UOM code, name and dimension are required",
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
    let p = match domain::authorize_principal(&p, "inventory.uom.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO units_of_measure(id,tenant_id,code,name,dimension) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(i.code.trim())
    .bind(i.name.trim())
    .bind(&i.dimension)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "UOM code already exists or data is invalid",
        );
    }
    let b = json!({"id":id,"code":i.code.trim(),"name":i.name.trim(),"dimension":i.dimension});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "uom.created",
        "unit_of_measure",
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
async fn list_conversions(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "inventory.uom.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "inventory.uom.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT c.id,c.item_id,c.from_uom_id,c.to_uom_id,c.factor::text FROM item_uom_conversions c WHERE c.tenant_id=$1 ORDER BY c.item_id").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"item_id":r.get::<Uuid,_>("item_id"),"from_uom_id":r.get::<Uuid,_>("from_uom_id"),"to_uom_id":r.get::<Uuid,_>("to_uom_id"),"factor":r.get::<String,_>("factor")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_conversion(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ConversionInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "inventory.uom.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    if i.from_uom_id == i.to_uom_id || !positive(&i.factor) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "conversion requires distinct units and a positive factor",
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
    let p = match domain::authorize_principal(&p, "inventory.uom.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let dims=sqlx::query("SELECT f.dimension=t.dimension AND f.is_active AND t.is_active FROM units_of_measure f JOIN units_of_measure t ON t.tenant_id=f.tenant_id WHERE f.tenant_id=$1 AND f.id=$2 AND t.id=$3").bind(p.tenant_id).bind(i.from_uom_id).bind(i.to_uom_id).fetch_optional(&mut *tx).await;
    if !matches!(dims,Ok(Some(row)) if row.get::<bool,_>(0)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "units must exist, be active and share a dimension",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO item_uom_conversions(id,tenant_id,item_id,from_uom_id,to_uom_id,factor) VALUES($1,$2,$3,$4,$5,$6::numeric)").bind(id).bind(p.tenant_id).bind(i.item_id).bind(i.from_uom_id).bind(i.to_uom_id).bind(&i.factor).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"item or unit conversion already exists or is invalid");}
    let b = json!({"id":id,"item_id":i.item_id,"from_uom_id":i.from_uom_id,"to_uom_id":i.to_uom_id,"factor":i.factor});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "item_uom_conversion.created",
        "item_uom_conversion",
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

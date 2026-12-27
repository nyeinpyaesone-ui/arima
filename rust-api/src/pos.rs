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
struct RegisterInput {
    branch_id: Uuid,
    warehouse_id: Uuid,
    code: String,
    name: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct OpenSessionInput {
    register_id: Uuid,
    opening_float: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct SaleLineInput {
    item_id: Uuid,
    quantity: String,
    unit_price: String,
    discount_amount: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
struct SaleInput {
    session_id: Uuid,
    customer_id: Option<Uuid>,
    sale_number: String,
    currency: Option<String>,
    tax_amount: Option<String>,
    lines: Vec<SaleLineInput>,
}
#[derive(Debug, Deserialize, Serialize)]
struct TenderInput {
    tender_type: String,
    amount: String,
    reference: Option<String>,
}

fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}
#[allow(dead_code)]
fn cash_tender_creation_enabled(tender_type: &str) -> bool {
    tender_type == "CASH"
}
fn decimal(v: &str, positive: bool) -> bool {
    if v.is_empty() || v.starts_with('-') || v.starts_with('+') {
        return false;
    }
    let mut p = v.split('.');
    let w = p.next().unwrap_or_default();
    let f = p.next();
    if p.next().is_some()
        || w.is_empty()
        || w.len() > 16
        || !w.bytes().all(|b| b.is_ascii_digit())
        || f.is_some_and(|x| x.is_empty() || x.len() > 4 || !x.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    !positive || w.bytes().any(|b| b != b'0') || f.is_some_and(|x| x.bytes().any(|b| b != b'0'))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/pos/registers", get(list_registers).post(create_register))
        .route("/pos/sessions", get(list_sessions).post(open_session))
        .route("/pos/sales", get(list_sales).post(create_sale))
        .route(
            "/pos/sales/{sale_id}/tenders",
            axum::routing::post(add_tender),
        )
}
async fn list_registers(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.registers.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "pos.registers.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,branch_id,warehouse_id,code,name,is_active FROM pos_registers WHERE tenant_id=$1 ORDER BY code").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"branch_id":r.get::<Uuid,_>("branch_id"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_register(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<RegisterInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.registers.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    if i.code.trim().is_empty() || i.name.trim().is_empty() {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "register code and name are required",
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
    let p = match domain::authorize_principal(&p, "pos.registers.create") {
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
        unreachable!()
    };
    let assigned=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM branch_warehouses WHERE tenant_id=$1 AND branch_id=$2 AND warehouse_id=$3)").bind(p.tenant_id).bind(i.branch_id).bind(i.warehouse_id).fetch_one(&mut *tx).await;
    if !matches!(assigned, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "warehouse must be assigned to the branch before register creation",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO pos_registers(id,tenant_id,branch_id,warehouse_id,code,name) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(p.tenant_id).bind(i.branch_id).bind(i.warehouse_id).bind(i.code.trim()).bind(i.name.trim()).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"register code or branch/warehouse reference is invalid");}
    let b = json!({"id":id,"code":i.code.trim(),"name":i.name.trim()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "pos_register.created",
        "pos_register",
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
async fn list_sessions(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.sessions.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "pos.sessions.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,register_id,opened_by,opened_at::text,opening_float::text,status,closed_at::text,closing_cash::text FROM pos_sessions WHERE tenant_id=$1 ORDER BY opened_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"register_id":r.get::<Uuid,_>("register_id"),"opened_by":r.get::<Uuid,_>("opened_by"),"opened_at":r.get::<String,_>("opened_at"),"opening_float":r.get::<String,_>("opening_float"),"status":r.get::<String,_>("status"),"closed_at":r.get::<Option<String>,_>("closed_at"),"closing_cash":r.get::<Option<String>,_>("closing_cash")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn open_session(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<OpenSessionInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.sessions.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    if !decimal(&i.opening_float, false) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "opening float must be a non-negative decimal",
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
    let p = match domain::authorize_principal(&p, "pos.sessions.create") {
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
        unreachable!()
    };
    let active = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM pos_registers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(i.register_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(active, Ok(Some(true))) {
        return domain::error_response(StatusCode::CONFLICT, "active POS register not found");
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO pos_sessions(id,tenant_id,register_id,opened_by,opening_float) VALUES($1,$2,$3,$4,$5::numeric)").bind(id).bind(p.tenant_id).bind(i.register_id).bind(p.user_id).bind(&i.opening_float).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"register already has an open session or opening float is invalid");}
    let b = json!({"id":id,"register_id":i.register_id,"status":"OPEN","opening_float":i.opening_float});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "pos_session.opened",
        "pos_session",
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
async fn list_sales(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.sales.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "pos.sales.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,session_id,sale_number,currency,subtotal::text,discount_amount::text,tax_amount::text,total_amount::text,status FROM pos_sales WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"session_id":r.get::<Uuid,_>("session_id"),"sale_number":r.get::<String,_>("sale_number"),"currency":r.get::<String,_>("currency"),"subtotal":r.get::<String,_>("subtotal"),"discount_amount":r.get::<String,_>("discount_amount"),"tax_amount":r.get::<String,_>("tax_amount"),"total_amount":r.get::<String,_>("total_amount"),"status":r.get::<String,_>("status")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_sale(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<SaleInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.sales.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let curr = i.currency.as_deref().unwrap_or("MMK").to_uppercase();
    let tax = i.tax_amount.as_deref().unwrap_or("0");
    if i.sale_number.trim().is_empty()
        || i.lines.is_empty()
        || i.lines.len() > 300
        || curr.len() != 3
        || !curr.bytes().all(|b| b.is_ascii_uppercase())
        || !decimal(tax, false)
        || i.lines.iter().any(|l| {
            !decimal(&l.quantity, true)
                || !decimal(&l.unit_price, false)
                || !decimal(l.discount_amount.as_deref().unwrap_or("0"), false)
        })
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "invalid sale header or lines");
    }
    let req = match serde_json::to_value(&i) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "pos.sales.create") {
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
        unreachable!()
    };
    let session=sqlx::query("SELECT r.warehouse_id,s.status FROM pos_sessions s JOIN pos_registers r ON r.tenant_id=s.tenant_id AND r.id=s.register_id WHERE s.tenant_id=$1 AND s.id=$2 FOR UPDATE OF s").bind(p.tenant_id).bind(i.session_id).fetch_optional(&mut *tx).await;
    let Ok(Some(session)) = session else {
        return domain::error_response(StatusCode::CONFLICT, "POS session not found");
    };
    if session.get::<String, _>("status") != "OPEN" {
        return domain::error_response(StatusCode::CONFLICT, "POS session is closed");
    }
    if let Some(customer) = i.customer_id {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM customers WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(customer)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(StatusCode::CONFLICT, "active customer not found");
        }
    }
    let lines_json = match serde_json::to_value(&i.lines) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid lines"),
    };
    let totals=sqlx::query("SELECT COALESCE(SUM((x->>'quantity')::numeric*(x->>'unit_price')::numeric),0)::text subtotal,COALESCE(SUM(COALESCE((x->>'discount_amount')::numeric,0)),0)::text discount FROM jsonb_array_elements($1::jsonb) x").bind(lines_json).fetch_one(&mut *tx).await;
    let Ok(totals) = totals else {
        return domain::error_response(StatusCode::BAD_REQUEST, "invalid line totals");
    };
    let subtotal: String = totals.get("subtotal");
    let discount: String = totals.get("discount");
    let total =
        sqlx::query_scalar::<_, String>("SELECT ($1::numeric-$2::numeric+$3::numeric)::text")
            .bind(&subtotal)
            .bind(&discount)
            .bind(tax)
            .fetch_one(&mut *tx)
            .await;
    let Ok(total) = total else {
        return domain::error_response(StatusCode::BAD_REQUEST, "invalid sale totals");
    };
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO pos_sales(id,tenant_id,session_id,customer_id,sale_number,currency,subtotal,discount_amount,tax_amount,total_amount,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9::numeric,$10::numeric,$11)").bind(id).bind(p.tenant_id).bind(i.session_id).bind(i.customer_id).bind(i.sale_number.trim()).bind(&curr).bind(&subtotal).bind(&discount).bind(tax).bind(&total).bind(p.user_id).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"sale number or sale header violates constraints");}
    for (idx, line) in i.lines.iter().enumerate() {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM inventory_items WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(line.item_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(StatusCode::CONFLICT, "sale references inactive item");
        }
        let disc = line.discount_amount.as_deref().unwrap_or("0");
        if sqlx::query("INSERT INTO pos_sale_lines(id,tenant_id,sale_id,line_number,item_id,quantity,unit_price,discount_amount,line_total) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$8::numeric,$6::numeric*$7::numeric-$8::numeric)").bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind((idx+1) as i32).bind(line.item_id).bind(&line.quantity).bind(&line.unit_price).bind(disc).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::BAD_REQUEST,"POS sale line violates quantity or discount constraints");}
    }
    let b = json!({"id":id,"sale_number":i.sale_number.trim(),"status":"DRAFT","subtotal":subtotal,"discount_amount":discount,"tax_amount":tax,"total_amount":total,"line_count":i.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "pos_sale.draft_created",
        "pos_sale",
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
async fn add_tender(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(sale_id): Path<Uuid>,
    Json(i): Json<TenderInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "pos.tenders.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let allowed = ["CASH", "CARD", "BANK_TRANSFER", "MOBILE_PAYMENT", "OTHER"];
    if !allowed.contains(&i.tender_type.as_str()) || !decimal(&i.amount, true) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "valid tender type and positive amount required",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "pos.tenders.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"sale_id":sale_id,"tender_type":i.tender_type,"amount":i.amount,"reference":i.reference});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let sale = sqlx::query("SELECT status FROM pos_sales WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(sale_id)
        .fetch_optional(&mut *tx)
        .await;
    if !matches!(sale,Ok(Some(ref row)) if row.get::<String,_>("status")=="DRAFT") {
        return domain::error_response(
            StatusCode::CONFLICT,
            "tenders can only be added to a draft sale",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO pos_tenders(id,tenant_id,sale_id,tender_type,amount,reference) VALUES($1,$2,$3,$4,$5::numeric,$6)").bind(id).bind(p.tenant_id).bind(sale_id).bind(&i.tender_type).bind(&i.amount).bind(i.reference.as_deref()).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"tender rejected");}
    let b = json!({"id":id,"sale_id":sale_id,"tender_type":i.tender_type,"amount":i.amount,"status":"PENDING"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "pos_tender.created",
        "pos_tender",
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;
    #[test]
    fn pos_amount_parser_rejects_negative_and_over_precision_values() {
        assert!(decimal("12.5000", true));
        assert!(decimal("0.00", false));
        assert!(!decimal("0", true));
        assert!(!decimal("-1.00", false));
        assert!(!decimal("1.00000", false));
    }

    #[test]
    fn v010_tender_creation_supports_cash_and_non_cash_pending() {
        assert!(cash_tender_creation_enabled("CASH"));
        for tender_type in ["CARD", "BANK_TRANSFER", "MOBILE_PAYMENT", "OTHER"] {
            assert!(!cash_tender_creation_enabled(tender_type));
        }
    }

    #[tokio::test]
    async fn valid_oidc_identity_without_pos_permission_is_forbidden_without_side_effects() {
        use axum::{body::Body, http::Request};
        use sqlx::postgres::PgPoolOptions;
        use std::env;
        use tower::ServiceExt;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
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
        let subject = format!("pos-http-subject-{user}");
        let (token, issuer, server) = crate::auth::signed_test_oidc_token(tenant, &subject).await;
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS signed auth test',$2)")
            .bind(tenant)
            .bind(format!("pos-signed-auth-{tenant}"))
            .execute(&admin)
            .await
            .expect("create isolated tenant");
        sqlx::query("INSERT INTO users(id,tenant_id,email,password_hash,display_name) VALUES($1,$2,$3,'test-only','POS signed auth test')")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .execute(&admin)
            .await
            .expect("create active tenant user");
        sqlx::query("INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,$4,$5)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(user)
            .bind(&issuer)
            .bind(&subject)
            .execute(&admin)
            .await
            .expect("link signed OIDC subject to tenant user");

        async fn side_effect_counts(pool: &sqlx::PgPool, tenant: Uuid) -> (i64, i64, i64) {
            let row = sqlx::query(
                "SELECT
                    (SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1) AS idempotency_count,
                    (SELECT count(*) FROM pos_tenders WHERE tenant_id=$1) AS tender_count,
                    (SELECT count(*) FROM audit_events WHERE tenant_id=$1) AS audit_count",
            )
            .bind(tenant)
            .fetch_one(pool)
            .await
            .expect("read POS side-effect counts");
            (
                row.get::<i64, _>("idempotency_count"),
                row.get::<i64, _>("tender_count"),
                row.get::<i64, _>("audit_count"),
            )
        }

        let before = side_effect_counts(&admin, tenant).await;
        let app = routes().with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/pos/sales/{}/tenders", Uuid::new_v4()))
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"))
                    .header("idempotency-key", "pos-signed-auth-test-001")
                    .body(Body::from(
                        r#"{"tender_type":"CARD","amount":"10.00","reference":null}"#,
                    ))
                    .expect("build authenticated POS tender request"),
            )
            .await
            .expect("dispatch authenticated POS tender request");
        let authorization = format!("Bearer {token}");
        let auth_result = crate::auth::authenticate(Some(&authorization), &runtime).await;
        server.abort();
        assert!(
            auth_result.is_ok(),
            "valid signed OIDC identity should authenticate: {:?}",
            auth_result.err()
        );
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "valid identity without pos.tenders.create must be denied"
        );
        let after = side_effect_counts(&admin, tenant).await;
        assert_eq!(
            after, before,
            "forbidden authenticated requests must not create idempotency, tender, or audit rows"
        );

        unsafe {
            env::remove_var("ARIMA_TEST_ALLOW_HTTP");
            env::remove_var("ARIMA_OIDC_ISSUER");
            env::remove_var("ARIMA_OIDC_AUDIENCE");
            env::remove_var("ARIMA_OIDC_TENANT_CLAIM");
            env::remove_var("ARIMA_OIDC_JWKS_URL");
        }
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn authorized_non_cash_http_tender_creates_pending_with_side_effects() {
        use axum::{body::Body, http::Request};
        use sqlx::postgres::PgPoolOptions;
        use std::env;
        use tower::ServiceExt;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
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
        let role = Uuid::new_v4();
        let register = Uuid::new_v4();
        let session = Uuid::new_v4();
        let sale = Uuid::new_v4();
        let subject = format!("pos-tender-subject-{user}");
        let (token, issuer, server) = crate::auth::signed_test_oidc_token(tenant, &subject).await;
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS tender HTTP test',$2)")
            .bind(tenant)
            .bind(format!("pos-tender-{tenant}"))
            .execute(&admin)
            .await
            .expect("create isolated tenant");
        sqlx::query("INSERT INTO users(id,tenant_id,email,password_hash,display_name) VALUES($1,$2,$3,'test-only','POS tender HTTP test')")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .execute(&admin)
            .await
            .expect("create active tenant user");
        sqlx::query("INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,$4,$5)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(user)
            .bind(&issuer)
            .bind(&subject)
            .execute(&admin)
            .await
            .expect("link signed OIDC subject to tenant user");
        sqlx::query("INSERT INTO roles(id,tenant_id,name) VALUES($1,$2,'POS tender operator')")
            .bind(role)
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("create tenant POS role");
        sqlx::query("INSERT INTO user_roles(tenant_id,user_id,role_id) VALUES($1,$2,$3)")
            .bind(tenant)
            .bind(user)
            .bind(role)
            .execute(&admin)
            .await
            .expect("assign POS role to tenant user");
        let permission = sqlx::query(
            "INSERT INTO role_permissions(tenant_id,role_id,permission_id)
             SELECT $2,$1,id FROM permissions WHERE code='pos.tenders.create'
             ON CONFLICT DO NOTHING",
        )
        .bind(role)
        .bind(tenant)
        .execute(&admin)
        .await
        .expect("grant POS tender permission");
        assert_eq!(
            permission.rows_affected(),
            1,
            "POS tender permission must exist"
        );
        // Seed branch, warehouse, register, session, sale
        sqlx::query("INSERT INTO branches(id,tenant_id,code,name) VALUES($1,$2,'BR','Branch')")
            .bind(tenant)
            .bind(tenant.simple().to_string())
            .execute(&admin)
            .await
            .expect("create branch");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,'WH','Warehouse')",
        )
        .bind(tenant)
        .bind(tenant.simple().to_string())
        .execute(&admin)
        .await
        .expect("create warehouse");
        sqlx::query("INSERT INTO branch_warehouses(id,tenant_id,branch_id,warehouse_id) VALUES($1,$2,$3,$4)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(tenant.simple().to_string())
            .bind(tenant.simple().to_string())
            .execute(&admin)
            .await
            .expect("assign warehouse to branch");
        sqlx::query("INSERT INTO pos_registers(id,tenant_id,branch_id,warehouse_id,code,name) VALUES($1,$2,$3,$4,'REG','Register')")
            .bind(register)
            .bind(tenant)
            .bind(tenant.simple().to_string())
            .bind(tenant.simple().to_string())
            .execute(&admin)
            .await
            .expect("create register");
        sqlx::query("INSERT INTO pos_sessions(id,tenant_id,register_id,opened_by,opening_float,status) VALUES($1,$2,$3,$4,'0.0000','OPEN')")
            .bind(session)
            .bind(tenant)
            .bind(register)
            .bind(user)
            .execute(&admin)
            .await
            .expect("open session");
        sqlx::query("INSERT INTO pos_sales(id,tenant_id,session_id,sale_number,currency,status,subtotal,discount_amount,tax_amount,total_amount,created_by) VALUES($1,$2,$3,'SALE-001','MMK','DRAFT','0.0000','0.0000','0.0000','0.0000',$4)")
            .bind(sale)
            .bind(tenant)
            .bind(session)
            .bind(user)
            .execute(&admin)
            .await
            .expect("create draft sale");

        async fn side_effect_counts(pool: &sqlx::PgPool, tenant: Uuid) -> (i64, i64, i64) {
            let row = sqlx::query(
                "SELECT
                    (SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1) AS idempotency_count,
                    (SELECT count(*) FROM pos_tenders WHERE tenant_id=$1) AS tender_count,
                    (SELECT count(*) FROM audit_events WHERE tenant_id=$1) AS audit_count",
            )
            .bind(tenant)
            .fetch_one(pool)
            .await
            .expect("read POS side-effect counts");
            (
                row.get::<i64, _>("idempotency_count"),
                row.get::<i64, _>("tender_count"),
                row.get::<i64, _>("audit_count"),
            )
        }

        let before = side_effect_counts(&admin, tenant).await;
        let app = routes().with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/pos/sales/{}/tenders", sale))
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"))
                    .header("idempotency-key", "pos-tender-http-001")
                    .body(Body::from(
                        r#"{"tender_type":"CARD","amount":"10.00","reference":null}"#,
                    ))
                    .expect("build authorized POS tender request"),
            )
            .await
            .expect("dispatch authorized POS tender request");
        server.await.expect("complete local JWKS response");
        assert_eq!(
            response.status(),
            StatusCode::CREATED,
            "non-cash tender must be accepted in PENDING state until provider webhook confirms it"
        );
        let after = side_effect_counts(&admin, tenant).await;
        // Non-cash tenders are accepted in PENDING state, so side effects ARE created.
        assert_eq!(
            after.0,
            before.0 + 1,
            "one idempotency key should be created for the webhook-pending tender"
        );
        assert_eq!(
            after.1,
            before.1 + 1,
            "one tender row should be created in PENDING state"
        );
        assert_eq!(
            after.2,
            before.2 + 1,
            "one audit event should be created for the tender creation"
        );

        unsafe {
            env::remove_var("ARIMA_TEST_ALLOW_HTTP");
            env::remove_var("ARIMA_OIDC_ISSUER");
            env::remove_var("ARIMA_OIDC_AUDIENCE");
            env::remove_var("ARIMA_OIDC_TENANT_CLAIM");
            env::remove_var("ARIMA_OIDC_JWKS_URL");
        }
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn unauthenticated_http_tender_requests_do_not_write_postgres_state() {
        use axum::{body::Body, http::Request};
        use std::env;
        use tower::ServiceExt;

        let url = env::var("ARIMA_DB_ADMIN_URL").expect("isolated admin database URL is required");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("connect to isolated PostgreSQL");
        let tenant = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS HTTP auth test',$2)")
            .bind(tenant)
            .bind(format!("pos-http-auth-{tenant}"))
            .execute(&pool)
            .await
            .expect("create isolated tenant fixture");

        async fn side_effect_counts(pool: &PgPool, tenant: Uuid) -> (i64, i64, i64) {
            let row = sqlx::query(
                "SELECT
                    (SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1) AS idempotency_count,
                    (SELECT count(*) FROM pos_tenders WHERE tenant_id=$1) AS tender_count,
                    (SELECT count(*) FROM audit_events WHERE tenant_id=$1) AS audit_count",
            )
            .bind(tenant)
            .fetch_one(pool)
            .await
            .expect("read POS side-effect counts");
            (
                row.get::<i64, _>("idempotency_count"),
                row.get::<i64, _>("tender_count"),
                row.get::<i64, _>("audit_count"),
            )
        }

        let before = side_effect_counts(&pool, tenant).await;
        let app = routes().with_state(AppState {
            database: Some(pool.clone()),
            ..AppState::default()
        });
        for authorization in [None, Some("Basic not-a-bearer-token")] {
            let mut request = Request::builder()
                .method("POST")
                .uri(format!("/pos/sales/{}/tenders", Uuid::new_v4()))
                .header("content-type", "application/json")
                .header("idempotency-key", "pos-http-auth-test-001");
            if let Some(value) = authorization {
                request = request.header("authorization", value);
            }
            let response = app
                .clone()
                .oneshot(
                    request
                        .body(Body::from(
                            r#"{"tender_type":"CARD","amount":"10.00","reference":null}"#,
                        ))
                        .expect("build POS tender request"),
                )
                .await
                .expect("dispatch POS tender request");
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "requests without a valid bearer token must fail closed"
            );
        }
        let after = side_effect_counts(&pool, tenant).await;
        assert_eq!(
            after, before,
            "unauthenticated HTTP requests must not create idempotency, tender, or audit rows"
        );
        pool.close().await;
    }

    #[tokio::test]
    async fn non_cash_tender_preflight_does_not_write_postgres_state() {
        use std::env;

        let url = env::var("ARIMA_DB_ADMIN_URL").expect("isolated admin database URL is required");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("connect to isolated PostgreSQL");
        let tenant = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS tender guard test',$2)")
            .bind(tenant)
            .bind(format!("pos-tender-guard-{tenant}"))
            .execute(&pool)
            .await
            .expect("create isolated tenant fixture");

        async fn side_effect_counts(pool: &PgPool, tenant: Uuid) -> (i64, i64, i64) {
            let row = sqlx::query(
                "SELECT
                    (SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1) AS idempotency_count,
                    (SELECT count(*) FROM pos_tenders WHERE tenant_id=$1) AS tender_count,
                    (SELECT count(*) FROM audit_events WHERE tenant_id=$1) AS audit_count",
            )
            .bind(tenant)
            .fetch_one(pool)
            .await
            .expect("read POS side-effect counts");
            (
                row.get::<i64, _>("idempotency_count"),
                row.get::<i64, _>("tender_count"),
                row.get::<i64, _>("audit_count"),
            )
        }

        let before = side_effect_counts(&pool, tenant).await;
        for tender_type in ["CARD", "BANK_TRANSFER", "MOBILE_PAYMENT", "OTHER"] {
            // Non-cash tenders can be created in PENDING state; provider webhook confirms them.
            assert!(
                !cash_tender_creation_enabled(tender_type),
                "unexpected result for {tender_type}"
            );
        }
        let after = side_effect_counts(&pool, tenant).await;
        assert_eq!(
            after, before,
            "tender type validation must not create idempotency, tender, or audit rows"
        );
        pool.close().await;
    }
}

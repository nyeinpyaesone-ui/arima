use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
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
struct BudgetInput {
    budget_number: String,
    fiscal_year: i32,
}

#[derive(Deserialize)]
struct BudgetLineInput {
    account_id: Uuid,
    amount: String,
}

#[derive(Deserialize)]
struct EncumbranceInput {
    encumbrance_number: String,
    budget_id: Uuid,
}

#[derive(Deserialize)]
struct EncumbranceLineInput {
    budget_line_id: Uuid,
    amount: String,
}

fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn positive_decimal(v: &str) -> bool {
    if v.is_empty() || v.starts_with('-') || v.starts_with('+') {
        return false;
    }
    let mut parts = v.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    parts.next().is_none()
        && !whole.is_empty()
        && whole.len() <= 16
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction
            .is_none_or(|f| !f.is_empty() && f.len() <= 4 && f.bytes().all(|b| b.is_ascii_digit()))
        && v.bytes().any(|b| b.is_ascii_digit() && b != b'0')
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/finance/budgets", get(list_budgets).post(create_budget))
        .route("/finance/budgets/{id}", get(get_budget))
        .route("/finance/budgets/{id}/approve", post(approve_budget))
        .route("/finance/budgets/{id}/lock", post(lock_budget))
        .route("/finance/budgets/{id}/lines", post(add_budget_line))
        .route(
            "/finance/encumbrances",
            get(list_encumbrances).post(create_encumbrance),
        )
        .route("/finance/encumbrances/{id}", get(get_encumbrance))
        .route(
            "/finance/encumbrances/{id}/lines",
            post(add_encumbrance_line),
        )
}

async fn list_budgets(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows = sqlx::query(
        "SELECT id,budget_number,fiscal_year,status,approved_by,approved_at,locked_by,locked_at,created_at::text AS created_at FROM budgets WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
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
                        "budget_number": r.get::<String, _>("budget_number"),
                        "fiscal_year": r.get::<i32, _>("fiscal_year"),
                        "status": r.get::<String, _>("status"),
                        "approved_by": r.get::<Option<Uuid>, _>("approved_by"),
                        "approved_at": r.get::<Option<String>, _>("approved_at"),
                        "locked_by": r.get::<Option<Uuid>, _>("locked_by"),
                        "locked_at": r.get::<Option<String>, _>("locked_at"),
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

async fn get_budget(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let header = sqlx::query(
        "SELECT id,budget_number,fiscal_year,status,approved_by,approved_at,locked_by,locked_at,created_at::text AS created_at FROM budgets WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let header = match header {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "budget not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let lines = sqlx::query(
        "SELECT id,line_number,account_id,amount::text AS amount,encumbered_amount::text AS encumbered_amount FROM budget_lines WHERE tenant_id=$1 AND budget_id=$2 ORDER BY line_number",
    )
    .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    match lines {
        Ok(v) => Json(json!({
            "id": header.get::<Uuid, _>("id"),
            "budget_number": header.get::<String, _>("budget_number"),
            "fiscal_year": header.get::<i32, _>("fiscal_year"),
            "status": header.get::<String, _>("status"),
            "approved_by": header.get::<Option<Uuid>, _>("approved_by"),
            "approved_at": header.get::<Option<String>, _>("approved_at"),
            "locked_by": header.get::<Option<Uuid>, _>("locked_by"),
            "locked_at": header.get::<Option<String>, _>("locked_at"),
            "created_at": header.get::<String, _>("created_at"),
            "lines": v.iter().map(|r| json!({
                "id": r.get::<Uuid, _>("id"),
                "line_number": r.get::<i32, _>("line_number"),
                "account_id": r.get::<Uuid, _>("account_id"),
                "amount": r.get::<String, _>("amount"),
                "encumbered_amount": r.get::<String, _>("encumbered_amount"),
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn create_budget(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<BudgetInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if input.budget_number.trim().is_empty() || input.budget_number.len() > 48 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "budget_number required, max 48 chars",
        )
        .into_response();
    }
    if input.fiscal_year < 1900 || input.fiscal_year > 2100 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "fiscal_year must be between 1900 and 2100",
        )
        .into_response();
    }
    let body = json!({"budget_number":input.budget_number,"fiscal_year":input.fiscal_year});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.create") {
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
        "INSERT INTO budgets(id,tenant_id,budget_number,fiscal_year,status,created_by) VALUES($1,$2,$3,$4,'DRAFT',$5)",
    )
    .bind(id).bind(p.tenant_id).bind(input.budget_number.trim()).bind(input.fiscal_year).bind(p.user_id)
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "budget violates tenant or uniqueness constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"budget_number":input.budget_number,"fiscal_year":input.fiscal_year,"status":"DRAFT"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.budget.created",
        "budget",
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

async fn add_budget_line(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<BudgetLineInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if !positive_decimal(&input.amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "amount must be a positive decimal",
        )
        .into_response();
    }
    let body = json!({"budget_id":id,"account_id":input.account_id,"amount":input.amount});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.create") {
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
    let b = sqlx::query("SELECT status FROM budgets WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    let b = match b {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "budget not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = b.get::<String, _>("status");
    if status != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "budget lines can only be added to DRAFT budgets",
        )
        .into_response();
    }
    let line_id = Uuid::new_v4();
    let line_number = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(MAX(line_number), 0) + 1 FROM budget_lines WHERE tenant_id=$1 AND budget_id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_one(&mut *tx).await;
    let line_number = match line_number {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let r = sqlx::query(
        "INSERT INTO budget_lines(id,tenant_id,budget_id,line_number,account_id,amount,encumbered_amount)
         VALUES($1,$2,$3,$4,$5,$6::numeric,0)",
    )
    .bind(line_id).bind(p.tenant_id).bind(id).bind(line_number).bind(input.account_id).bind(&input.amount)
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(StatusCode::CONFLICT, "budget line violates constraints")
            .into_response();
    }
    let response = json!({"id":line_id,"line_number":line_number,"account_id":input.account_id,"amount":input.amount});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.budget.line_added",
        "budget_line",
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

async fn approve_budget(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.approve").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"action":"approve_budget","id":id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.approve") {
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
    let b = sqlx::query("SELECT status FROM budgets WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    let b = match b {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "budget not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = b.get::<String, _>("status");
    if status != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only DRAFT budgets can be approved")
            .into_response();
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on budgets).
    let mediated = sqlx::query_scalar("SELECT public.arima_budget_approve($1, $2, $3)")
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
        return domain::error_response(StatusCode::CONFLICT, "budget transition failed")
            .into_response();
    }
    let response = json!({"id":id,"status":"APPROVED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.budget.approved",
        "budget",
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

async fn lock_budget(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.budget.lock").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let body = json!({"action":"lock_budget","id":id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.budget.lock") {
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
    let b = sqlx::query("SELECT status FROM budgets WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    let b = match b {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "budget not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = b.get::<String, _>("status");
    if status != "APPROVED" {
        return domain::error_response(StatusCode::CONFLICT, "only APPROVED budgets can be locked")
            .into_response();
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on budgets).
    let mediated = sqlx::query_scalar("SELECT public.arima_budget_lock($1, $2, $3)")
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
        return domain::error_response(StatusCode::CONFLICT, "budget transition failed")
            .into_response();
    }
    let response = json!({"id":id,"status":"LOCKED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.budget.locked",
        "budget",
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

async fn list_encumbrances(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.encumbrance.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.encumbrance.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let rows = sqlx::query(
        "SELECT id,encumbrance_number,budget_id,status,created_at::text AS created_at FROM encumbrances WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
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
                        "encumbrance_number": r.get::<String, _>("encumbrance_number"),
                        "budget_id": r.get::<Uuid, _>("budget_id"),
                        "status": r.get::<String, _>("status"),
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

async fn get_encumbrance(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.encumbrance.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.encumbrance.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let header = sqlx::query(
        "SELECT id,encumbrance_number,budget_id,status,created_at::text AS created_at FROM encumbrances WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let header = match header {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "encumbrance not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let lines = sqlx::query(
        "SELECT id,line_number,budget_line_id,amount::text AS amount,released_amount::text AS released_amount FROM encumbrance_lines WHERE tenant_id=$1 AND encumbrance_id=$2 ORDER BY line_number",
    )
    .bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    match lines {
        Ok(v) => Json(json!({
            "id": header.get::<Uuid, _>("id"),
            "encumbrance_number": header.get::<String, _>("encumbrance_number"),
            "budget_id": header.get::<Uuid, _>("budget_id"),
            "status": header.get::<String, _>("status"),
            "created_at": header.get::<String, _>("created_at"),
            "lines": v.iter().map(|r| json!({
                "id": r.get::<Uuid, _>("id"),
                "line_number": r.get::<i32, _>("line_number"),
                "budget_line_id": r.get::<Uuid, _>("budget_line_id"),
                "amount": r.get::<String, _>("amount"),
                "released_amount": r.get::<String, _>("released_amount"),
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn create_encumbrance(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<EncumbranceInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.encumbrance.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if input.encumbrance_number.trim().is_empty() || input.encumbrance_number.len() > 48 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "encumbrance_number required, max 48 chars",
        )
        .into_response();
    }
    let body = json!({"encumbrance_number":input.encumbrance_number,"budget_id":input.budget_id});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.encumbrance.create") {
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
    let b = sqlx::query("SELECT status FROM budgets WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(input.budget_id)
        .fetch_optional(&mut *tx)
        .await;
    let b = match b {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "budget not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = b.get::<String, _>("status");
    if status != "APPROVED" && status != "LOCKED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "encumbrance requires APPROVED or LOCKED budget",
        )
        .into_response();
    }
    let id = Uuid::new_v4();
    let r = sqlx::query(
        "INSERT INTO encumbrances(id,tenant_id,encumbrance_number,budget_id,status,created_by) VALUES($1,$2,$3,$4,'ACTIVE',$5)",
    )
    .bind(id).bind(p.tenant_id).bind(input.encumbrance_number.trim()).bind(input.budget_id).bind(p.user_id)
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "encumbrance violates tenant or uniqueness constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"encumbrance_number":input.encumbrance_number,"budget_id":input.budget_id,"status":"ACTIVE"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.encumbrance.created",
        "encumbrance",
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

async fn add_encumbrance_line(
    Path(id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<EncumbranceLineInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::authorize(&h, &pool, "finance.encumbrance.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if !positive_decimal(&input.amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "amount must be a positive decimal",
        )
        .into_response();
    }
    let body =
        json!({"encumbrance_id":id,"budget_line_id":input.budget_line_id,"amount":input.amount});
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "finance.encumbrance.create") {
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
    let e = sqlx::query(
        "SELECT status,budget_id FROM encumbrances WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let e = match e {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "encumbrance not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let status = e.get::<String, _>("status");
    if status != "ACTIVE" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "encumbrance lines can only be added to ACTIVE encumbrances",
        )
        .into_response();
    }
    let budget_id = e.get::<Uuid, _>("budget_id");
    let bl = sqlx::query(
        "SELECT id,amount,encumbered_amount, encumbered_amount + $4::numeric > amount AS would_exceed FROM budget_lines WHERE tenant_id=$1 AND id=$2 AND budget_id=$3 FOR UPDATE",
    )
    .bind(p.tenant_id).bind(input.budget_line_id).bind(budget_id).bind(&input.amount).fetch_optional(&mut *tx).await;
    let bl = match bl {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(
                StatusCode::NOT_FOUND,
                "budget line not found in this budget",
            )
            .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    // Authoritative availability check in NUMERIC arithmetic on the locked row
    // (exact for NUMERIC(20,4)); the previous f64 comparison plus
    // `unwrap_or(0.0)` defaults were a precision and fail-open hazard on a
    // financial control decision.
    if bl.get::<bool, _>("would_exceed") {
        return domain::error_response(
            StatusCode::CONFLICT,
            "encumbrance would exceed budget line amount",
        )
        .into_response();
    }
    let line_id = Uuid::new_v4();
    let line_number = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(MAX(line_number), 0) + 1 FROM encumbrance_lines WHERE tenant_id=$1 AND encumbrance_id=$2",
    )
    .bind(p.tenant_id).bind(id).fetch_one(&mut *tx).await;
    let line_number = match line_number {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let r = sqlx::query(
        "INSERT INTO encumbrance_lines(id,tenant_id,encumbrance_id,line_number,budget_line_id,amount,released_amount)
         VALUES($1,$2,$3,$4,$5,$6::numeric,0)",
    )
    .bind(line_id).bind(p.tenant_id).bind(id).bind(line_number).bind(input.budget_line_id).bind(&input.amount)
    .execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "encumbrance line violates constraints",
        )
        .into_response();
    }
    // Mediated transition (ACL contract: runtime has no direct UPDATE on budget_lines).
    let mediated = sqlx::query_scalar("SELECT public.arima_budget_line_encumber($1, $2, $3)")
        .bind(p.tenant_id)
        .bind(input.budget_line_id)
        .bind(&input.amount)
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
        return domain::error_response(StatusCode::CONFLICT, "budget transition failed")
            .into_response();
    }
    let response = json!({"id":line_id,"line_number":line_number,"budget_line_id":input.budget_line_id,"amount":input.amount});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "finance.encumbrance.line_added",
        "encumbrance_line",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_decimal_rejects_invalid() {
        assert!(!positive_decimal(""));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("-5"));
        assert!(!positive_decimal("abc"));
        assert!(positive_decimal("10"));
        assert!(positive_decimal("10.50"));
        assert!(positive_decimal("0.01"));
        assert!(!positive_decimal("1e5"));
        assert!(!positive_decimal("inf"));
        assert!(!positive_decimal("1.12345"));
        assert!(positive_decimal("0.5"));
    }
}

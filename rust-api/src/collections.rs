//! AR collections: dunning worklist, levels/actions and promise-to-pay.
//!
//! The worklist is read-only and derived from posted sales invoices, posted
//! receipt allocations effective as of the requested date, active dunning
//! levels, append-only dunning actions and open promises. Dunning levels can
//! only be configured/deactivated; dunning actions are append-only; promises
//! are resolved in place and never deleted. All mutations are tenant-scoped,
//! permission-checked, idempotent and audited in the same transaction.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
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

#[derive(Debug, Deserialize)]
struct AsOfQuery {
    as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateDunningLevel {
    level_number: i32,
    name: String,
    days_overdue_min: i32,
}

#[derive(Debug, Deserialize)]
struct CreateDunningAction {
    invoice_id: Uuid,
    level_id: Uuid,
    action_type: String,
    occurred_on: String,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateCustomerPromise {
    invoice_id: Uuid,
    promised_amount: String,
    promised_on: String,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResolveCustomerPromise {
    status: String,
    resolution_note: Option<String>,
}

fn key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| (8..=200).contains(&value.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn positive_decimal(value: &str) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 16
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.is_some_and(|part| {
            part.is_empty() || part.len() > 4 || !part.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return false;
    }
    whole.bytes().any(|byte| byte != b'0')
        || fraction.is_some_and(|part| part.bytes().any(|byte| byte != b'0'))
}

fn valid_date_shape(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn valid_action_type(value: &str) -> bool {
    matches!(value, "REMINDER" | "CALL" | "EMAIL" | "LETTER" | "OTHER")
}

fn valid_promise_status(value: &str) -> bool {
    matches!(value, "KEPT" | "BROKEN" | "CANCELLED")
}

fn valid_note(note: &str) -> bool {
    note.chars().count() <= 1000
}

fn db_error_status(error: &sqlx::Error) -> StatusCode {
    match error {
        sqlx::Error::Database(db) => match db.code().as_deref() {
            Some(code) if code.starts_with("22") => StatusCode::BAD_REQUEST,
            Some("23505") => StatusCode::CONFLICT,
            Some("23502" | "23503" | "23514" | "P0001") => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        },
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/finance/collections/worklist", get(worklist))
        .route(
            "/finance/dunning-levels",
            get(list_dunning_levels).post(create_dunning_level),
        )
        .route(
            "/finance/dunning-levels/{level_id}/deactivate",
            post(deactivate_dunning_level),
        )
        .route(
            "/finance/dunning-actions",
            get(list_dunning_actions).post(create_dunning_action),
        )
        .route(
            "/finance/customer-promises",
            get(list_customer_promises).post(create_customer_promise),
        )
        .route(
            "/finance/customer-promises/{promise_id}/resolve",
            post(resolve_customer_promise),
        )
}

async fn worklist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AsOfQuery>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let as_of = match query.as_of.as_deref() {
        Some(value) => {
            let value = value.trim();
            if !valid_date_shape(value) {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "as_of must be a valid YYYY-MM-DD date",
                );
            }
            Some(value)
        }
        None => None,
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.read").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };

    let rows = match sqlx::query(
        "WITH open_invoices AS (
            SELECT i.id, i.invoice_number, i.customer_id, c.name AS customer_name,
                   i.currency, i.due_date::text AS due_date,
                   i.total_amount::text AS invoice_total,
                   (i.total_amount - COALESCE((
                       SELECT SUM(a.amount)
                         FROM customer_receipt_allocations a
                         JOIN customer_receipts r
                           ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                        WHERE a.tenant_id = i.tenant_id
                          AND a.invoice_id = i.id
                          AND r.status = 'POSTED'
                          AND r.received_on <= COALESCE($2::date, CURRENT_DATE)
                   ), 0))::text AS outstanding,
                   GREATEST(
                       COALESCE($2::date, CURRENT_DATE)
                         - COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE)),
                       0
                   )::int AS days_overdue,
                   CASE
                       WHEN COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE))
                            >= COALESCE($2::date, CURRENT_DATE) THEN 'CURRENT'
                       WHEN COALESCE($2::date, CURRENT_DATE)
                            - COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE)) <= 30
                            THEN 'DAYS_1_30'
                       WHEN COALESCE($2::date, CURRENT_DATE)
                            - COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE)) <= 60
                            THEN 'DAYS_31_60'
                       WHEN COALESCE($2::date, CURRENT_DATE)
                            - COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE)) <= 90
                            THEN 'DAYS_61_90'
                       ELSE 'OVER_90'
                   END AS aging_bucket
              FROM sales_invoices i
              JOIN customers c
                ON c.tenant_id = i.tenant_id AND c.id = i.customer_id
             WHERE i.tenant_id = $1
               AND i.status = 'POSTED'
               AND COALESCE(i.due_date, COALESCE($2::date, CURRENT_DATE))
                   <= COALESCE($2::date, CURRENT_DATE)
               AND i.total_amount > COALESCE((
                   SELECT SUM(a.amount)
                     FROM customer_receipt_allocations a
                     JOIN customer_receipts r
                       ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                    WHERE a.tenant_id = i.tenant_id
                      AND a.invoice_id = i.id
                      AND r.status = 'POSTED'
                      AND r.received_on <= COALESCE($2::date, CURRENT_DATE)
               ), 0)
        )
        SELECT o.*,
               (SELECT jsonb_build_object(
                    'id', l.id,
                    'level_number', l.level_number,
                    'name', l.name,
                    'days_overdue_min', l.days_overdue_min
                )
                  FROM dunning_levels l
                 WHERE l.tenant_id = $1
                   AND l.is_active = true
                   AND l.days_overdue_min <= o.days_overdue
                 ORDER BY l.days_overdue_min DESC, l.level_number DESC
                 LIMIT 1) AS current_dunning_level,
               (SELECT jsonb_build_object(
                    'id', a.id,
                    'level_id', a.level_id,
                    'action_type', a.action_type,
                    'occurred_on', a.occurred_on::text,
                    'note', a.note,
                    'created_by', a.created_by,
                    'created_at', a.created_at::text
                )
                  FROM dunning_actions a
                 WHERE a.tenant_id = $1
                   AND a.invoice_id = o.id
                 ORDER BY a.occurred_on DESC, a.created_at DESC, a.id DESC
                 LIMIT 1) AS last_dunning_action,
               (SELECT jsonb_build_object(
                    'id', p.id,
                    'promised_amount', p.promised_amount::text,
                    'promised_on', p.promised_on::text,
                    'note', p.note,
                    'created_by', p.created_by,
                    'created_at', p.created_at::text
                )
                  FROM customer_promises p
                 WHERE p.tenant_id = $1
                   AND p.invoice_id = o.id
                   AND p.status = 'OPEN'
                 ORDER BY p.promised_on ASC, p.created_at ASC
                 LIMIT 1) AS open_promise
          FROM open_invoices o
         ORDER BY o.days_overdue DESC, o.invoice_number ASC",
    )
    .bind(principal.tenant_id)
    .bind(as_of)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(err) if db_error_status(&err) == StatusCode::BAD_REQUEST => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "as_of must be a valid YYYY-MM-DD date",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "collections worklist unavailable",
            );
        }
    };

    let resolved_as_of =
        match sqlx::query_scalar::<_, String>("SELECT COALESCE($1::date, CURRENT_DATE)::text")
            .bind(as_of)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "as_of must be a valid YYYY-MM-DD date",
                );
            }
        };

    let invoices: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "invoice_id": row.get::<Uuid, _>("id"),
                "invoice_number": row.get::<String, _>("invoice_number"),
                "customer_id": row.get::<Uuid, _>("customer_id"),
                "customer_name": row.get::<String, _>("customer_name"),
                "currency": row.get::<String, _>("currency"),
                "due_date": row.try_get::<Option<String>, _>("due_date").ok().flatten(),
                "invoice_total": row.get::<String, _>("invoice_total"),
                "outstanding": row.get::<String, _>("outstanding"),
                "days_overdue": row.get::<i32, _>("days_overdue"),
                "aging_bucket": row.get::<String, _>("aging_bucket"),
                "current_dunning_level": row.try_get::<Option<Value>, _>("current_dunning_level").ok().flatten(),
                "last_dunning_action": row.try_get::<Option<Value>, _>("last_dunning_action").ok().flatten(),
                "open_promise": row.try_get::<Option<Value>, _>("open_promise").ok().flatten()
            })
        })
        .collect();
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(json!({
        "as_of": resolved_as_of,
        "invoice_count": invoices.len(),
        "invoices": invoices
    }))
    .into_response()
}

async fn list_dunning_levels(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.read").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, level_number, name, days_overdue_min, is_active,
                created_by, created_at::text AS created_at
           FROM dunning_levels
          WHERE tenant_id = $1
          ORDER BY level_number",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "dunning levels unavailable",
            );
        }
    };
    let body: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "level_number": row.get::<i32, _>("level_number"),
                "name": row.get::<String, _>("name"),
                "days_overdue_min": row.get::<i32, _>("days_overdue_min"),
                "is_active": row.get::<bool, _>("is_active"),
                "created_by": row.get::<Uuid, _>("created_by"),
                "created_at": row.get::<String, _>("created_at")
            })
        })
        .collect();
    Json(Value::Array(body)).into_response()
}

async fn create_dunning_level(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateDunningLevel>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.configure").await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "Idempotency-Key required"),
    };
    let name = input.name.trim();
    if !(1..=10).contains(&input.level_number)
        || !(0..=3650).contains(&input.days_overdue_min)
        || name.is_empty()
        || name.chars().count() > 80
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "dunning level number, name and days overdue threshold are invalid",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.configure") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({
        "operation": "create_dunning_level",
        "level_number": input.level_number,
        "name": name,
        "days_overdue_min": input.days_overdue_min
    });
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let id = Uuid::new_v4();
    let created_at = match sqlx::query(
        "INSERT INTO dunning_levels
            (id, tenant_id, level_number, name, days_overdue_min, is_active, created_by)
         VALUES ($1, $2, $3, $4, $5, true, $6)
         RETURNING created_at::text",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(input.level_number)
    .bind(name)
    .bind(input.days_overdue_min)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row.get::<String, _>("created_at"),
        Err(err) => {
            return domain::error_response(
                db_error_status(&err),
                "dunning level could not be created",
            );
        }
    };
    let body = json!({
        "id": id,
        "level_number": input.level_number,
        "name": name,
        "days_overdue_min": input.days_overdue_min,
        "is_active": true,
        "created_by": principal.user_id,
        "created_at": created_at
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "dunning_level.created",
        "dunning_level",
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

async fn deactivate_dunning_level(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(level_id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.configure").await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "Idempotency-Key required"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.configure") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({"operation": "deactivate_dunning_level", "level_id": level_id});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let row = match sqlx::query(
        "SELECT level_number, name, days_overdue_min, is_active,
                created_by, created_at::text AS created_at
           FROM dunning_levels
          WHERE tenant_id = $1 AND id = $2
          FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(level_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "dunning level not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if !row.get::<bool, _>("is_active") {
        return domain::error_response(StatusCode::CONFLICT, "dunning level is already inactive");
    }
    match sqlx::query(
        "UPDATE dunning_levels
            SET is_active = false
          WHERE tenant_id = $1 AND id = $2 AND is_active = true",
    )
    .bind(principal.tenant_id)
    .bind(level_id)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "dunning level state transition failed",
            );
        }
        Err(err) => {
            return domain::error_response(
                db_error_status(&err),
                "dunning level could not be deactivated",
            );
        }
    }
    let body = json!({
        "id": level_id,
        "level_number": row.get::<i32, _>("level_number"),
        "name": row.get::<String, _>("name"),
        "days_overdue_min": row.get::<i32, _>("days_overdue_min"),
        "is_active": false,
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "dunning_level.deactivated",
        "dunning_level",
        level_id,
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
    Json(body).into_response()
}

async fn list_dunning_actions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.read").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, invoice_id, level_id, action_type, occurred_on::text AS occurred_on,
                note, created_by, created_at::text AS created_at
           FROM dunning_actions
          WHERE tenant_id = $1
          ORDER BY occurred_on DESC, created_at DESC, id DESC
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "dunning actions unavailable",
            );
        }
    };
    let body: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "invoice_id": row.get::<Uuid, _>("invoice_id"),
                "level_id": row.get::<Uuid, _>("level_id"),
                "action_type": row.get::<String, _>("action_type"),
                "occurred_on": row.get::<String, _>("occurred_on"),
                "note": row.get::<String, _>("note"),
                "created_by": row.get::<Uuid, _>("created_by"),
                "created_at": row.get::<String, _>("created_at")
            })
        })
        .collect();
    Json(Value::Array(body)).into_response()
}

async fn create_dunning_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateDunningAction>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.record").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "Idempotency-Key required"),
    };
    let action_type = input.action_type.trim().to_ascii_uppercase();
    let occurred_on = input.occurred_on.trim();
    let note = input.note.unwrap_or_default().trim().to_owned();
    if !valid_action_type(&action_type) || !valid_date_shape(occurred_on) || !valid_note(&note) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "action type, occurred_on date or note is invalid",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.record") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({
        "operation": "record_dunning_action",
        "invoice_id": input.invoice_id,
        "level_id": input.level_id,
        "action_type": action_type,
        "occurred_on": occurred_on,
        "note": note
    });
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let invoice = match sqlx::query(
        "SELECT i.status,
                ($3::date < i.created_at::date) AS predates_invoice,
                GREATEST(($3::date - COALESCE(i.due_date, $3::date)), 0)::int AS days_overdue,
                (i.total_amount - COALESCE((
                    SELECT SUM(a.amount)
                      FROM customer_receipt_allocations a
                      JOIN customer_receipts r
                        ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                     WHERE a.tenant_id = i.tenant_id
                       AND a.invoice_id = i.id
                       AND r.status = 'POSTED'
                       AND r.received_on <= $3::date
                ), 0)) > 0 AS has_outstanding
           FROM sales_invoices i
          WHERE i.tenant_id = $1 AND i.id = $2
          FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.invoice_id)
    .bind(occurred_on)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "sales invoice not found");
        }
        Err(err) if db_error_status(&err) == StatusCode::BAD_REQUEST => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "occurred_on must be a valid YYYY-MM-DD date",
            );
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if invoice.get::<String, _>("status") != "POSTED" {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dunning action requires a posted sales invoice",
        );
    }
    if invoice.get::<bool, _>("predates_invoice") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dunning action cannot predate the invoice",
        );
    }
    if !invoice.get::<bool, _>("has_outstanding") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dunning action requires an outstanding invoice balance",
        );
    }
    let level = match sqlx::query(
        "SELECT is_active, days_overdue_min
           FROM dunning_levels
          WHERE tenant_id = $1 AND id = $2
          FOR SHARE",
    )
    .bind(principal.tenant_id)
    .bind(input.level_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "dunning level not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if !level.get::<bool, _>("is_active") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dunning action requires an active dunning level",
        );
    }
    if invoice.get::<i32, _>("days_overdue") < level.get::<i32, _>("days_overdue_min") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dunning level days-overdue threshold is not met",
        );
    }
    let id = Uuid::new_v4();
    let created_at = match sqlx::query(
        "INSERT INTO dunning_actions
            (id, tenant_id, invoice_id, level_id, action_type, occurred_on, note, created_by)
         VALUES ($1, $2, $3, $4, $5, $6::date, $7, $8)
         RETURNING created_at::text",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(input.invoice_id)
    .bind(input.level_id)
    .bind(&action_type)
    .bind(occurred_on)
    .bind(&note)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row.get::<String, _>("created_at"),
        Err(err) => {
            return domain::error_response(
                db_error_status(&err),
                "dunning action could not be recorded",
            );
        }
    };
    let body = json!({
        "id": id,
        "invoice_id": input.invoice_id,
        "level_id": input.level_id,
        "action_type": action_type,
        "occurred_on": occurred_on,
        "note": note,
        "created_by": principal.user_id,
        "created_at": created_at
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "dunning_action.recorded",
        "dunning_action",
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

async fn list_customer_promises(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.collections.read").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.collections.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, invoice_id, promised_amount::text AS promised_amount,
                promised_on::text AS promised_on, status, note, created_by,
                created_at::text AS created_at, resolved_by,
                resolved_at::text AS resolved_at, resolution_note
           FROM customer_promises
          WHERE tenant_id = $1
          ORDER BY created_at DESC
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "customer promises unavailable",
            );
        }
    };
    let body: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "invoice_id": row.get::<Uuid, _>("invoice_id"),
                "promised_amount": row.get::<String, _>("promised_amount"),
                "promised_on": row.get::<String, _>("promised_on"),
                "status": row.get::<String, _>("status"),
                "note": row.get::<String, _>("note"),
                "created_by": row.get::<Uuid, _>("created_by"),
                "created_at": row.get::<String, _>("created_at"),
                "resolved_by": row.try_get::<Option<Uuid>, _>("resolved_by").ok().flatten(),
                "resolved_at": row.try_get::<Option<String>, _>("resolved_at").ok().flatten(),
                "resolution_note": row.get::<String, _>("resolution_note")
            })
        })
        .collect();
    Json(Value::Array(body)).into_response()
}

async fn create_customer_promise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateCustomerPromise>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.collections.promises.create").await {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "Idempotency-Key required"),
    };
    let promised_on = input.promised_on.trim();
    let note = input.note.unwrap_or_default().trim().to_owned();
    if !positive_decimal(&input.promised_amount)
        || !valid_date_shape(promised_on)
        || !valid_note(&note)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "promised amount, promised_on date or note is invalid",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "finance.collections.promises.create") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let request = json!({
        "operation": "create_customer_promise",
        "invoice_id": input.invoice_id,
        "promised_amount": input.promised_amount,
        "promised_on": promised_on,
        "note": note
    });
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let invoice = match sqlx::query(
        "SELECT i.status,
                ($3::date < CURRENT_DATE) AS date_in_past,
                ($2::numeric > 0 AND $2::numeric <= i.total_amount - COALESCE((
                    SELECT SUM(a.amount)
                      FROM customer_receipt_allocations a
                      JOIN customer_receipts r
                        ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                     WHERE a.tenant_id = i.tenant_id
                       AND a.invoice_id = i.id
                       AND r.status = 'POSTED'
                       AND r.received_on <= CURRENT_DATE
                ), 0)) AS amount_within_outstanding
           FROM sales_invoices i
          WHERE i.tenant_id = $1 AND i.id = $4
          FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(&input.promised_amount)
    .bind(promised_on)
    .bind(input.invoice_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "sales invoice not found");
        }
        Err(err) if db_error_status(&err) == StatusCode::BAD_REQUEST => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "promised_on must be a valid YYYY-MM-DD date",
            );
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if invoice.get::<String, _>("status") != "POSTED" {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "promise requires a posted sales invoice",
        );
    }
    if invoice.get::<bool, _>("date_in_past") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "promise date cannot be in the past",
        );
    }
    if !invoice.get::<bool, _>("amount_within_outstanding") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "promise amount exceeds invoice outstanding balance",
        );
    }
    let id = Uuid::new_v4();
    let inserted = match sqlx::query(
        "INSERT INTO customer_promises
            (id, tenant_id, invoice_id, promised_amount, promised_on, status, note, created_by)
         VALUES ($1, $2, $3, $4::numeric, $5::date, 'OPEN', $6, $7)
         RETURNING promised_amount::text AS promised_amount,
                   promised_on::text AS promised_on,
                   created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(input.invoice_id)
    .bind(&input.promised_amount)
    .bind(promised_on)
    .bind(&note)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "invoice already has an open promise",
            );
        }
        Err(err) => {
            return domain::error_response(
                db_error_status(&err),
                "customer promise could not be created",
            );
        }
    };
    let body = json!({
        "id": id,
        "invoice_id": input.invoice_id,
        "promised_amount": inserted.get::<String, _>("promised_amount"),
        "promised_on": inserted.get::<String, _>("promised_on"),
        "status": "OPEN",
        "note": note,
        "created_by": principal.user_id,
        "created_at": inserted.get::<String, _>("created_at"),
        "resolved_by": Value::Null,
        "resolved_at": Value::Null,
        "resolution_note": ""
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "customer_promise.created",
        "customer_promise",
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

async fn resolve_customer_promise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(promise_id): Path<Uuid>,
    Json(input): Json<ResolveCustomerPromise>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.collections.promises.resolve").await {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "Idempotency-Key required"),
    };
    let status = input.status.trim().to_ascii_uppercase();
    let resolution_note = input.resolution_note.unwrap_or_default().trim().to_owned();
    if !valid_promise_status(&status) || !valid_note(&resolution_note) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "promise resolution status or note is invalid",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "finance.collections.promises.resolve") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let request = json!({
        "operation": "resolve_customer_promise",
        "promise_id": promise_id,
        "status": status,
        "resolution_note": resolution_note
    });
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let existing = match sqlx::query(
        "SELECT status FROM customer_promises
          WHERE tenant_id = $1 AND id = $2
          FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(promise_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "customer promise not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if existing.get::<String, _>("status") != "OPEN" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "resolved customer promises are final",
        );
    }
    let updated = match sqlx::query(
        "UPDATE customer_promises
            SET status = $3, resolved_by = $4, resolved_at = now(), resolution_note = $5
          WHERE tenant_id = $1 AND id = $2 AND status = 'OPEN'
          RETURNING id, invoice_id, promised_amount::text AS promised_amount,
                    promised_on::text AS promised_on, status, note, created_by,
                    created_at::text AS created_at, resolved_by,
                    resolved_at::text AS resolved_at, resolution_note",
    )
    .bind(principal.tenant_id)
    .bind(promise_id)
    .bind(&status)
    .bind(principal.user_id)
    .bind(&resolution_note)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "customer promise state transition failed",
            );
        }
        Err(err) => {
            return domain::error_response(
                db_error_status(&err),
                "customer promise could not be resolved",
            );
        }
    };
    let body = json!({
        "id": updated.get::<Uuid, _>("id"),
        "invoice_id": updated.get::<Uuid, _>("invoice_id"),
        "promised_amount": updated.get::<String, _>("promised_amount"),
        "promised_on": updated.get::<String, _>("promised_on"),
        "status": updated.get::<String, _>("status"),
        "note": updated.get::<String, _>("note"),
        "created_by": updated.get::<Uuid, _>("created_by"),
        "created_at": updated.get::<String, _>("created_at"),
        "resolved_by": updated.try_get::<Option<Uuid>, _>("resolved_by").ok().flatten(),
        "resolved_at": updated.try_get::<Option<String>, _>("resolved_at").ok().flatten(),
        "resolution_note": updated.get::<String, _>("resolution_note")
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "customer_promise.resolved",
        "customer_promise",
        promise_id,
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
    Json(body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::http::Method;
    use serde_json::json;
    use sqlx::PgPool;

    async fn db_date(admin: &PgPool, expression: &str) -> String {
        let sql = format!("SELECT ({expression})::date::text");
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
            .fetch_one(admin)
            .await
            .expect("read database-relative date")
    }

    #[test]
    fn validates_decimal_dates_enums_and_notes() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("0.0000"));
        assert!(!positive_decimal("-1"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("1.00000"));
        assert!(!positive_decimal("10000000000000000"));

        assert!(valid_date_shape("2026-12-20"));
        assert!(!valid_date_shape("20-12-2026"));
        assert!(!valid_date_shape("2026-12-2"));

        assert!(valid_action_type("REMINDER"));
        assert!(!valid_action_type("VISIT"));
        assert!(valid_promise_status("KEPT"));
        assert!(!valid_promise_status("OPEN"));
        assert!(valid_note(""));
        assert!(valid_note(&"n".repeat(1000)));
        assert!(!valid_note(&"n".repeat(1001)));
    }

    async fn ensure_fixture_ledger(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        tenant: Uuid,
    ) -> (Uuid, Uuid, Uuid, Uuid) {
        let period: Uuid = match sqlx::query_scalar(
            "SELECT id FROM accounting_periods
              WHERE tenant_id = $1 AND status = 'OPEN'
                AND starts_on <= CURRENT_DATE AND ends_on >= CURRENT_DATE
              ORDER BY starts_on DESC
              LIMIT 1",
        )
        .bind(tenant)
        .fetch_optional(&mut **tx)
        .await
        .expect("lookup fixture accounting period")
        {
            Some(existing) => existing,
            None => {
                let period = Uuid::new_v4();
                sqlx::query(
                    "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on)
                     VALUES($1,$2,$3,date_trunc('month',CURRENT_DATE)::date,(date_trunc('month',CURRENT_DATE)+interval '1 month - 1 day')::date)",
                )
                .bind(period)
                .bind(tenant)
                .bind(format!("Collections fixture {period}"))
                .execute(&mut **tx)
                .await
                .expect("seed fixture accounting period");
                period
            }
        };

        let mut accounts = [Uuid::nil(); 3];
        for (idx, (code, name, account_type, normal_balance)) in [
            ("1000", "Cash", "ASSET", "DEBIT"),
            ("1100", "Receivables", "ASSET", "DEBIT"),
            ("4000", "Revenue", "REVENUE", "CREDIT"),
        ]
        .into_iter()
        .enumerate()
        {
            let existing: Option<Uuid> =
                sqlx::query_scalar("SELECT id FROM accounts WHERE tenant_id = $1 AND code = $2")
                    .bind(tenant)
                    .bind(code)
                    .fetch_optional(&mut **tx)
                    .await
                    .expect("lookup fixture ledger account");
            let account = match existing {
                Some(account) => account,
                None => {
                    let account = Uuid::new_v4();
                    sqlx::query(
                        "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance)
                         VALUES($1,$2,$3,$4,$5,$6)",
                    )
                    .bind(account)
                    .bind(tenant)
                    .bind(code)
                    .bind(name)
                    .bind(account_type)
                    .bind(normal_balance)
                    .execute(&mut **tx)
                    .await
                    .expect("seed fixture ledger account");
                    account
                }
            };
            accounts[idx] = account;
        }
        (period, accounts[0], accounts[1], accounts[2])
    }

    async fn post_journal(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        tenant: Uuid,
        user: Uuid,
        period: Uuid,
        debit_account: Uuid,
        credit_account: Uuid,
        amount: &str,
    ) -> Uuid {
        let journal = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency)
             VALUES($1,$2,$3,$4,$5,CURRENT_DATE,'Collections fixture journal','MMK')",
        )
        .bind(journal)
        .bind(tenant)
        .bind(period)
        .bind(user)
        .bind(format!("J-{}", journal.simple()))
        .execute(&mut **tx)
        .await
        .expect("seed fixture draft journal");
        for (line, account, debit, credit) in [
            (1, debit_account, amount, "0"),
            (2, credit_account, "0", amount),
        ] {
            sqlx::query(
                "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,debit,credit)
                 VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)",
            )
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(journal)
            .bind(account)
            .bind(line)
            .bind(debit)
            .bind(credit)
            .execute(&mut **tx)
            .await
            .expect("seed fixture journal line");
        }
        sqlx::query(
            "UPDATE journal_entries SET status='POSTED', posted_at=now() WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(journal)
        .execute(&mut **tx)
        .await
        .expect("post fixture journal");
        journal
    }

    async fn seed_customer_and_invoice(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        suffix: &str,
        status: &str,
        total: &str,
        due_date: &str,
    ) -> Uuid {
        let customer = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO customers(id, tenant_id, code, name, currency, credit_limit)
             VALUES ($1, $2, $3, $4, 'MMK', 0)",
        )
        .bind(customer)
        .bind(tenant)
        .bind(format!("C-{}", customer.simple()))
        .bind(format!("Customer {suffix}"))
        .execute(admin)
        .await
        .expect("seed customer");
        let invoice = Uuid::new_v4();
        let mut tx = admin.begin().await.expect("begin invoice fixture");
        let (period, _cash, receivable, revenue) = ensure_fixture_ledger(&mut tx, tenant).await;
        let journal = if status == "POSTED" {
            Some(post_journal(&mut tx, tenant, user, period, receivable, revenue, total).await)
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO sales_invoices
                (id, tenant_id, customer_id, invoice_number, currency, subtotal,
                 tax_amount, total_amount, status, due_date, created_by, posted_journal_id)
             VALUES ($1, $2, $3, $4, 'MMK', $5::numeric, 0, $5::numeric, $6, $8::date, $7, $9)",
        )
        .bind(invoice)
        .bind(tenant)
        .bind(customer)
        .bind(format!("INV-{suffix}-{invoice}"))
        .bind(total)
        .bind(status)
        .bind(user)
        .bind(due_date)
        .bind(journal)
        .execute(&mut *tx)
        .await
        .expect("seed sales invoice");
        tx.commit().await.expect("commit invoice fixture");
        invoice
    }

    async fn seed_posted_receipt(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        invoice: Uuid,
        amount: &str,
        received_on: &str,
    ) {
        let receipt = Uuid::new_v4();
        let mut tx = admin.begin().await.expect("begin receipt fixture");
        let customer: Uuid = sqlx::query_scalar(
            "SELECT customer_id FROM sales_invoices WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(invoice)
        .fetch_one(&mut *tx)
        .await
        .expect("read invoice customer");
        let (period, cash, receivable, _revenue) = ensure_fixture_ledger(&mut tx, tenant).await;
        let journal = post_journal(&mut tx, tenant, user, period, cash, receivable, amount).await;
        sqlx::query(
            "INSERT INTO customer_receipts
                (id, tenant_id, customer_id, receipt_number, currency, amount,
                 received_on, created_by)
             VALUES ($1, $2, $3, $4, 'MMK', $5::numeric, $6::date, $7)",
        )
        .bind(receipt)
        .bind(tenant)
        .bind(customer)
        .bind(format!("RCPT-{receipt}"))
        .bind(amount)
        .bind(received_on)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("seed draft receipt");
        sqlx::query(
            "INSERT INTO customer_receipt_allocations
                (id, tenant_id, receipt_id, invoice_id, amount)
             VALUES ($1, $2, $3, $4, $5::numeric)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(receipt)
        .bind(invoice)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .expect("seed receipt allocation");
        sqlx::query(
            "UPDATE customer_receipts SET status='POSTED', posted_journal_id=$3
             WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(receipt)
        .bind(journal)
        .execute(&mut *tx)
        .await
        .expect("post fixture receipt");
        tx.commit().await.expect("commit receipt fixture");
    }

    #[tokio::test]
    async fn collections_worklist_and_mutations_are_scoped_audited_and_idempotent() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let all_permissions = [
            "finance.collections.read",
            "finance.collections.configure",
            "finance.collections.record",
            "finance.collections.promises.create",
            "finance.collections.promises.resolve",
        ];
        let identity = seed_identity(&admin, "collections", &all_permissions).await;
        let denied = seed_identity(&admin, "collections-denied", &["sales.invoices.read"]).await;
        let foreign = seed_identity(&admin, "collections-foreign", &all_permissions).await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let today = db_date(&admin, "CURRENT_DATE").await;
        let yesterday = db_date(&admin, "CURRENT_DATE - 1").await;
        let tomorrow = db_date(&admin, "CURRENT_DATE + 1").await;
        let due_old = db_date(&admin, "CURRENT_DATE - 40").await;
        let due_later = db_date(&admin, "CURRENT_DATE - 30").await;
        let due_recent = db_date(&admin, "CURRENT_DATE - 10").await;
        let due_future = db_date(&admin, "CURRENT_DATE + 16").await;
        let due_draft = db_date(&admin, "CURRENT_DATE - 49").await;
        let received_paid = db_date(&admin, "CURRENT_DATE - 30").await;
        let received_later = db_date(&admin, "CURRENT_DATE + 5").await;

        let old_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "old",
            "POSTED",
            "100.0000",
            due_old.as_str(),
        )
        .await;
        let recent_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "recent",
            "POSTED",
            "80.0000",
            due_recent.as_str(),
        )
        .await;
        let future_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "future",
            "POSTED",
            "50.0000",
            due_future.as_str(),
        )
        .await;
        let draft_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "draft",
            "DRAFT",
            "70.0000",
            due_draft.as_str(),
        )
        .await;
        let paid_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "paid",
            "POSTED",
            "40.0000",
            due_draft.as_str(),
        )
        .await;
        seed_posted_receipt(
            &admin,
            tenant,
            user,
            paid_invoice,
            "40.0000",
            &received_paid,
        )
        .await;
        let later_receipt_invoice = seed_customer_and_invoice(
            &admin,
            tenant,
            user,
            "later",
            "POSTED",
            "60.0000",
            due_later.as_str(),
        )
        .await;
        seed_posted_receipt(
            &admin,
            tenant,
            user,
            later_receipt_invoice,
            "20.0000",
            &received_later,
        )
        .await;
        let foreign_invoice = seed_customer_and_invoice(
            &admin,
            foreign.tenant,
            foreign.user,
            "foreign",
            "POSTED",
            "999.0000",
            due_old.as_str(),
        )
        .await;

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let worklist_uri = format!("/finance/collections/worklist?as_of={today}");
        let worklist_uri = worklist_uri.as_str();

        // `denied` was seeded before `foreign`, so global OIDC env currently matches
        // `foreign`'s issuer. Re-point it at `denied`'s issuer so JWT validation reaches
        // authorization (expect 403, not 401).
        crate::auth::test_select_issuer(&denied.issuer).await;
        let (denied_status, _) =
            send_json(&app, Method::GET, worklist_uri, &denied.token, None, None).await;
        assert_eq!(denied_status, StatusCode::FORBIDDEN);
        let (denied_write, _) = send_json(
            &app,
            Method::GET,
            "/finance/dunning-levels",
            &denied.token,
            None,
            None,
        )
        .await;
        assert_eq!(denied_write, StatusCode::FORBIDDEN);

        // `identity` was seeded before `denied`/`foreign`, so re-point global OIDC env at
        // `identity`'s issuer for the identity-scoped requests below.
        crate::auth::test_select_issuer(&identity.issuer).await;

        // Create two levels with idempotent retries.
        let create_level_body = json!({
            "level_number": 1,
            "name": "Reminder",
            "days_overdue_min": 30
        });
        let (status, level_one) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-levels",
            &token,
            Some("level-create-001"),
            Some(create_level_body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let level_one_id = level_one["id"].as_str().expect("level id").to_owned();
        let (replay_status, replay_body) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-levels",
            &token,
            Some("level-create-001"),
            Some(create_level_body),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay_body, level_one);
        let (conflict_status, _) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-levels",
            &token,
            Some("level-create-001"),
            Some(json!({"level_number": 2, "name": "Second", "days_overdue_min": 60})),
        )
        .await;
        assert_eq!(conflict_status, StatusCode::CONFLICT);

        let (status, level_two) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-levels",
            &token,
            Some("level-create-002"),
            Some(json!({"level_number": 2, "name": "Escalation", "days_overdue_min": 60})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let level_two_id = level_two["id"].as_str().expect("level two id").to_owned();

        // Record a valid action at day 40 for the oldest invoice.
        let (status, action) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-actions",
            &token,
            Some("action-create-001"),
            Some(json!({
                "invoice_id": old_invoice,
                "level_id": level_one_id,
                "action_type": "REMINDER",
                "occurred_on": today.as_str(),
                "note": "First notice"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(action["action_type"], json!("REMINDER"));
        let (status, action_replay) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-actions",
            &token,
            Some("action-create-001"),
            Some(json!({
                "invoice_id": old_invoice,
                "level_id": level_one_id,
                "action_type": "REMINDER",
                "occurred_on": today.as_str(),
                "note": "First notice"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(action_replay, action);
        // Threshold not met for level two on the recent invoice (10 days overdue).
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-actions",
            &token,
            Some("action-create-002"),
            Some(json!({
                "invoice_id": recent_invoice,
                "level_id": level_two_id,
                "action_type": "CALL",
                "occurred_on": today.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        // Foreign tenant cannot act on this tenant's invoice. Re-point global OIDC env at
        // `foreign`'s issuer so its token validates.
        crate::auth::test_select_issuer(&foreign.issuer).await;
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/dunning-actions",
            &foreign.token,
            Some("action-foreign-001"),
            Some(json!({
                "invoice_id": old_invoice,
                "level_id": level_one_id,
                "action_type": "CALL",
                "occurred_on": today.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        // Back to `identity`'s issuer for the identity-scoped requests below.
        crate::auth::test_select_issuer(&identity.issuer).await;

        // Promise-to-pay create and resolve flow.
        let (status, promise) = send_json(
            &app,
            Method::POST,
            "/finance/customer-promises",
            &token,
            Some("promise-create-001"),
            Some(json!({
                "invoice_id": old_invoice,
                "promised_amount": "100",
                "promised_on": tomorrow.as_str(),
                "note": "Promised tomorrow"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(promise["promised_amount"], json!("100.0000"));
        assert_eq!(promise["status"], json!("OPEN"));
        let promise_id = promise["id"].as_str().expect("promise id").to_owned();
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/customer-promises",
            &token,
            Some("promise-create-002"),
            Some(json!({
                "invoice_id": old_invoice,
                "promised_amount": "10",
                "promised_on": tomorrow.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // Worklist includes only posted, due, unpaid invoices in this tenant,
        // ordered by days overdue descending, with aging/level/action/promise.
        let (status, worklist) =
            send_json(&app, Method::GET, worklist_uri, &token, None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(worklist["as_of"], json!(today.as_str()));
        let invoices = worklist["invoices"].as_array().expect("worklist invoices");
        let ids: Vec<String> = invoices
            .iter()
            .map(|row| row["invoice_id"].as_str().expect("invoice id").to_owned())
            .collect();
        assert_eq!(
            ids,
            vec![
                old_invoice.to_string(),
                later_receipt_invoice.to_string(),
                recent_invoice.to_string()
            ],
            "expected old, later-receipt and recent invoices in days-overdue order"
        );
        let excluded = [
            future_invoice.to_string(),
            draft_invoice.to_string(),
            paid_invoice.to_string(),
            foreign_invoice.to_string(),
        ];
        assert!(ids.iter().all(|id| !excluded.contains(id)));
        assert_eq!(invoices[0]["days_overdue"], json!(40));
        assert_eq!(invoices[0]["aging_bucket"], json!("DAYS_31_60"));
        assert_eq!(
            invoices[0]["current_dunning_level"]["id"],
            json!(level_one_id)
        );
        assert_eq!(invoices[0]["last_dunning_action"]["id"], action["id"]);
        assert_eq!(invoices[0]["open_promise"]["id"], json!(promise_id));
        assert_eq!(invoices[0]["outstanding"], json!("100.0000"));
        assert_eq!(invoices[1]["outstanding"], json!("60.0000"));
        assert_eq!(invoices[1]["days_overdue"], json!(30));
        assert_eq!(invoices[1]["aging_bucket"], json!("DAYS_1_30"));

        // Reads never take customer locks; a row lock held elsewhere must not block.
        let mut locked = admin.begin().await.expect("lock transaction");
        sqlx::query("SELECT id FROM sales_invoices WHERE id = $1 FOR UPDATE")
            .bind(old_invoice)
            .fetch_one(&mut *locked)
            .await
            .expect("lock invoice");
        let read = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            send_json(&app, Method::GET, worklist_uri, &token, None, None),
        )
        .await
        .expect("worklist read must not block on business row locks");
        assert_eq!(read.0, StatusCode::OK);
        locked.rollback().await.expect("release invoice lock");

        // List endpoints are tenant-scoped.
        let (status, actions) = send_json(
            &app,
            Method::GET,
            "/finance/dunning-actions",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(actions.as_array().map(Vec::len), Some(1));
        let (status, levels) = send_json(
            &app,
            Method::GET,
            "/finance/dunning-levels",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(levels.as_array().map(Vec::len), Some(2));
        let (status, promises) = send_json(
            &app,
            Method::GET,
            "/finance/customer-promises",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(promises.as_array().map(Vec::len), Some(1));
        // Re-point global OIDC env at `foreign`'s issuer for the foreign list requests.
        crate::auth::test_select_issuer(&foreign.issuer).await;
        let (status, foreign_worklist) =
            send_json(&app, Method::GET, worklist_uri, &foreign.token, None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            foreign_worklist["invoices"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            foreign_worklist["invoices"][0]["invoice_id"],
            json!(foreign_invoice)
        );
        let (status, foreign_actions) = send_json(
            &app,
            Method::GET,
            "/finance/dunning-actions",
            &foreign.token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(foreign_actions.as_array().map(Vec::len), Some(0));
        let (status, foreign_promises) = send_json(
            &app,
            Method::GET,
            "/finance/customer-promises",
            &foreign.token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(foreign_promises.as_array().map(Vec::len), Some(0));

        // Resolve once; replay returns the resolution, second resolution conflicts.
        let resolve_uri = format!("/finance/customer-promises/{promise_id}/resolve");
        let resolve_body = json!({"status": "KEPT", "resolution_note": "Paid"});
        // Back to `identity`'s issuer for the remaining identity-scoped requests.
        crate::auth::test_select_issuer(&identity.issuer).await;
        let (status, resolved) = send_json(
            &app,
            Method::POST,
            &resolve_uri,
            &token,
            Some("promise-resolve-001"),
            Some(resolve_body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(resolved["status"], json!("KEPT"));
        assert_eq!(resolved["resolution_note"], json!("Paid"));
        assert!(resolved["resolved_by"].is_string());
        assert!(resolved["resolved_at"].is_string());
        let (status, replay) = send_json(
            &app,
            Method::POST,
            &resolve_uri,
            &token,
            Some("promise-resolve-001"),
            Some(resolve_body),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(replay, resolved);
        let (status, _) = send_json(
            &app,
            Method::POST,
            &resolve_uri,
            &token,
            Some("promise-resolve-002"),
            Some(json!({"status": "BROKEN"})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // Deactivate level once and verify the immutable transition.
        let deactivate_uri = format!("/finance/dunning-levels/{level_one_id}/deactivate");
        let (status, deactivated) = send_json(
            &app,
            Method::POST,
            &deactivate_uri,
            &token,
            Some("level-deactivate-001"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(deactivated["is_active"], json!(false));
        let (status, _) = send_json(
            &app,
            Method::POST,
            &deactivate_uri,
            &token,
            Some("level-deactivate-002"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // Past promise date and over-outstanding amounts are rejected.
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/customer-promises",
            &token,
            Some("promise-create-003"),
            Some(json!({
                "invoice_id": recent_invoice,
                "promised_amount": "10",
                "promised_on": yesterday.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/customer-promises",
            &token,
            Some("promise-create-004"),
            Some(json!({
                "invoice_id": recent_invoice,
                "promised_amount": "80.0001",
                "promised_on": tomorrow.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/finance/customer-promises",
            &token,
            Some("promise-create-005"),
            Some(json!({
                "invoice_id": recent_invoice,
                "promised_amount": "10.00000",
                "promised_on": tomorrow.as_str()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        identity.finish().await;
        denied.finish().await;
        foreign.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

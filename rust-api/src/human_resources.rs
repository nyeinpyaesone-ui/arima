//! Human Resources module — employee and attendance management.
//! ADR-018: HR owner; routes under `/api/v1/people/employees` and `/api/v1/people/attendance`.
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::validation::valid_text;
use crate::{AppState, domain};

// Strict shape checks; PostgreSQL performs authoritative date/time parsing.
fn chrono_date_invalid(value: &str) -> bool {
    value.len() != 10
        || value.as_bytes().get(4) != Some(&b'-')
        || value.as_bytes().get(7) != Some(&b'-')
        || !value
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn chrono_timestamp_invalid(value: &str) -> bool {
    value.len() < 20
        || !value.contains('T')
        || !(value.ends_with('Z')
            || value.contains('+')
            || value.rfind('-').is_some_and(|i| i > 10))
}

async fn begin<'a>(
    pool: &'a PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, Response> {
    domain::begin_tenant_detailed(pool, tenant)
        .await
        .map_err(|(status, detail)| domain::error_response(status, detail))
}

async fn actor(
    headers: &HeaderMap,
    pool: &PgPool,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize(headers, pool, permission)
        .await
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

fn actor_in_tx(
    principal: &crate::auth::Principal,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize_principal(principal, permission)
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

#[derive(Debug, Deserialize, Serialize)]
struct EmployeeInput {
    employee_number: String,
    first_name: String,
    #[serde(default)]
    last_name: String,
    email: Option<String>,
    phone: Option<String>,
    department: Option<String>,
    job_title: Option<String>,
    hire_date: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct AttendanceInput {
    employee_id: Uuid,
    work_date: String,
    clock_in_at: String,
    clock_out_at: Option<String>,
    note: Option<String>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/people/employees",
            get(list_employees).post(create_employee),
        )
        .route(
            "/people/attendance",
            get(list_attendance).post(record_attendance),
        )
}

/// List all employees for the authenticated tenant.
#[allow(dead_code)]
async fn list_employees(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "people.employees.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let _ = actor_in_tx(&principal, "people.employees.read");
    let rows = sqlx::query("SELECT id, employee_number, first_name, last_name, email, phone, department, job_title, employment_status, hire_date::text FROM employees WHERE tenant_id=$1 ORDER BY employee_number LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id":r.get::<Uuid,_>("id"),
                        "employee_number":r.get::<String,_>("employee_number"),
                        "first_name":r.get::<String,_>("first_name"),
                        "last_name":r.get::<String,_>("last_name"),
                        "email":r.get::<Option<String>,_>("email"),
                        "phone":r.get::<Option<String>,_>("phone"),
                        "department":r.get::<Option<String>,_>("department"),
                        "job_title":r.get::<Option<String>,_>("job_title"),
                        "employment_status":r.get::<String,_>("employment_status"),
                        "hire_date":r.get::<String,_>("hire_date")
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "employee query failed"),
    }
}

/// Create a new employee.
#[allow(dead_code)]
async fn create_employee(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<EmployeeInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "people.employees.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !valid_text(&input.employee_number, 40)
        || !valid_text(&input.first_name, 100)
        || input.last_name.len() > 100
        || input.department.as_deref().is_some_and(|v| v.len() > 100)
        || input.job_title.as_deref().is_some_and(|v| v.len() > 120)
        || input.email.as_deref().is_some_and(|v| v.len() > 320)
        || input.phone.as_deref().is_some_and(|v| v.len() > 40)
        || !valid_text(&input.hire_date, 10)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "employee data validation failed");
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "people.employees.create") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    let result = sqlx::query("INSERT INTO employees(id,tenant_id,employee_number,first_name,last_name,email,phone,department,job_title,hire_date,employment_status,created_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
        .bind(id).bind(p.tenant_id).bind(input.employee_number.trim()).bind(input.first_name.trim()).bind(input.last_name.trim())
        .bind(input.email.as_deref()).bind(input.phone.as_deref()).bind(input.department.as_deref()).bind(input.job_title.as_deref())
        .bind(&input.hire_date).bind("ACTIVE").bind(p.user_id).execute(&mut *tx).await;
    if result.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "employee number or employee data violates tenant constraints",
        );
    }
    let body = json!({"id":id,"employee_number":input.employee_number.trim(),"employment_status":"ACTIVE"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "employee.created",
        "employee",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::PeopleEmployeeCreated,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 201, body.clone())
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

/// List all attendance entries for the authenticated tenant.
#[allow(dead_code)]
async fn list_attendance(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "people.attendance.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let _ = actor_in_tx(&principal, "people.attendance.read");
    let rows = sqlx::query("SELECT a.id,a.employee_id,e.employee_number,a.work_date::text,a.clock_in_at::text,a.clock_out_at::text,a.note FROM attendance_entries a JOIN employees e ON e.tenant_id=a.tenant_id AND e.id=a.employee_id WHERE a.tenant_id=$1 ORDER BY a.work_date DESC LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id":r.get::<Uuid,_>("id"),
                        "employee_id":r.get::<Uuid,_>("employee_id"),
                        "employee_number":r.get::<String,_>("employee_number"),
                        "work_date":r.get::<String,_>("work_date"),
                        "clock_in_at":r.get::<String,_>("clock_in_at"),
                        "clock_out_at":r.get::<Option<String>,_>("clock_out_at"),
                        "note":r.get::<String,_>("note")
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => {
            domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "attendance query failed")
        }
    }
}

/// Record attendance for an employee.
#[allow(dead_code)]
async fn record_attendance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<AttendanceInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "people.attendance.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if chrono_date_invalid(&input.work_date)
        || chrono_timestamp_invalid(&input.clock_in_at)
        || input
            .clock_out_at
            .as_deref()
            .is_some_and(chrono_timestamp_invalid)
        || input.note.as_deref().is_some_and(|v| v.len() > 500)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "attendance date/time or note is invalid",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "people.attendance.create") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO attendance_entries(id,tenant_id,employee_id,work_date,clock_in_at,clock_out_at,note,recorded_by) SELECT $1,$2,e.id,$4::date,$5::timestamptz,$6::timestamptz,$7,$8 FROM employees e WHERE e.tenant_id=$2 AND e.id=$3 AND e.employment_status='ACTIVE'")
        .bind(id).bind(p.tenant_id).bind(&input.employee_id).bind(&input.work_date).bind(&input.clock_in_at)
        .bind(input.clock_out_at.as_deref()).bind(input.note.as_deref().unwrap_or("")).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() || inserted.as_ref().is_ok_and(|r| r.rows_affected() != 1) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "attendance already exists or employee is not active in this tenant",
        );
    }
    let body = json!({"id":id,"employee_id":input.employee_id,"work_date":input.work_date});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "attendance.recorded",
        "attendance_entry",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::PeopleAttendanceRecorded,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 201, body.clone())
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

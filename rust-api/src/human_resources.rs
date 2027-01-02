use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

use crate::erp_common::{actor, actor_in_tx, begin, chrono_date_invalid, chrono_timestamp_invalid};
use crate::validation::valid_text;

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
    let p = match actor_in_tx(&principal, "people.employees.read") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows = sqlx::query("SELECT id,employee_number,first_name,last_name,email,phone,department,job_title,employment_status,hire_date::text FROM employees WHERE tenant_id=$1 ORDER BY employee_number LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"),"employee_number":r.get::<String,_>("employee_number"),
            "first_name":r.get::<String,_>("first_name"),"last_name":r.get::<String,_>("last_name"),
            "email":r.get::<Option<String>,_>("email"),"phone":r.get::<Option<String>,_>("phone"),
            "department":r.get::<Option<String>,_>("department"),"job_title":r.get::<Option<String>,_>("job_title"),
            "employment_status":r.get::<String,_>("employment_status"),"hire_date":r.get::<String,_>("hire_date")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "employee query failed"),
    }
}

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
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !valid_text(&input.employee_number, 40)
        || !valid_text(&input.first_name, 100)
        || input.last_name.len() > 100
        || input.department.as_deref().is_some_and(|v| v.len() > 100)
        || input.job_title.as_deref().is_some_and(|v| v.len() > 120)
        || input.email.as_deref().is_some_and(|v| v.len() > 320)
        || input.phone.as_deref().is_some_and(|v| v.len() > 40)
        || chrono_date_invalid(&input.hire_date)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "employee fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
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
    let result = sqlx::query("INSERT INTO employees(id,tenant_id,employee_number,first_name,last_name,email,phone,department,job_title,hire_date,created_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::date,$11)")
        .bind(id).bind(p.tenant_id).bind(input.employee_number.trim()).bind(input.first_name.trim()).bind(input.last_name.trim())
        .bind(input.email.as_deref()).bind(input.phone.as_deref()).bind(input.department.as_deref()).bind(input.job_title.as_deref())
        .bind(&input.hire_date).bind(p.user_id).execute(&mut *tx).await;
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
    let p = match actor_in_tx(&principal, "people.attendance.read") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows = sqlx::query("SELECT a.id,a.employee_id,e.employee_number,a.work_date::text,a.clock_in_at::text,a.clock_out_at::text,a.note FROM attendance_entries a JOIN employees e ON e.tenant_id=a.tenant_id AND e.id=a.employee_id WHERE a.tenant_id=$1 ORDER BY a.work_date DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"),"employee_id":r.get::<Uuid,_>("employee_id"),
            "employee_number":r.get::<String,_>("employee_number"),"work_date":r.get::<String,_>("work_date"),
            "clock_in_at":r.get::<String,_>("clock_in_at"),"clock_out_at":r.get::<Option<String>,_>("clock_out_at"),
            "note":r.get::<String,_>("note")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "attendance query failed"),
    }
}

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
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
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
        .bind(id).bind(p.tenant_id).bind(input.employee_id).bind(&input.work_date).bind(&input.clock_in_at)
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

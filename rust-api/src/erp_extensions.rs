use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn pool(state: &AppState) -> Result<PgPool, Response> {
    state.database.clone().ok_or_else(|| {
        domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    })
}

async fn begin<'a>(
    pool: &'a PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, Response> {
    let mut tx = pool.begin().await.map_err(|_| {
        domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    })?;
    domain::set_tenant(&mut tx, tenant).await.map_err(|_| {
        domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "tenant context unavailable",
        )
    })?;
    Ok(tx)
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

async fn actor_in_tx(
    headers: &HeaderMap,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize_in_transaction(headers, tx, permission)
        .await
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

async fn enqueue_outbox(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO integration_outbox(id,tenant_id,event_type,aggregate_type,aggregate_id,payload) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(Uuid::new_v4()).bind(tenant).bind(event_type).bind(aggregate_type).bind(aggregate_id).bind(payload)
        .execute(&mut **tx).await?;
    Ok(())
}

fn replay(claim: IdempotencyResult) -> Result<Uuid, Response> {
    match claim {
        IdempotencyResult::New(id) => Ok(id),
        IdempotencyResult::Replay(status, body) => Err((
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response()),
    }
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.trim().len() <= max
}

fn valid_quantity(value: &str) -> bool {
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
        && value.bytes().any(|b| b.is_ascii_digit() && b != b'0')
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

#[derive(Debug, Deserialize, Serialize)]
struct BomLineInput {
    component_item_id: Uuid,
    quantity: String,
    #[serde(default)]
    scrap_percent: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct BomInput {
    code: String,
    name: String,
    output_item_id: Uuid,
    output_quantity: String,
    lines: Vec<BomLineInput>,
}

#[derive(Debug, Deserialize, Serialize)]
struct WorkOrderInput {
    order_number: String,
    bom_id: Uuid,
    output_item_id: Uuid,
    planned_quantity: String,
    planned_start: Option<String>,
    planned_end: Option<String>,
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
        .route("/manufacturing/boms", get(list_boms).post(create_bom))
        .route(
            "/manufacturing/boms/{id}/activate",
            axum::routing::post(activate_bom),
        )
        .route(
            "/manufacturing/work-orders",
            get(list_work_orders).post(create_work_order),
        )
        .route(
            "/manufacturing/work-orders/{id}/release",
            axum::routing::post(release_work_order),
        )
        .route("/integrations/outbox", get(list_outbox))
}

async fn list_employees(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "people.employees.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "people.employees.read").await {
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
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "people.employees.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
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
    let p = match actor_in_tx(&headers, &mut tx, "people.employees.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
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
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "people.employee.created",
            "employee",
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
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "people.attendance.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "people.attendance.read").await {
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
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "people.attendance.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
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
    let p = match actor_in_tx(&headers, &mut tx, "people.attendance.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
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
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "people.attendance.recorded",
            "attendance_entry",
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

async fn list_boms(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.boms.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows=sqlx::query("SELECT b.id,b.code,b.name,b.output_item_id,b.output_quantity::text,b.status,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',l.id,'line_number',l.line_number,'component_item_id',l.component_item_id,'quantity',l.quantity::text,'scrap_percent',l.scrap_percent::text) ORDER BY l.line_number) FROM bill_of_material_lines l WHERE l.tenant_id=b.tenant_id AND l.bom_id=b.id),'[]'::jsonb) AS lines FROM bills_of_material b WHERE b.tenant_id=$1 ORDER BY b.code LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"output_item_id":r.get::<Uuid,_>("output_item_id"),"output_quantity":r.get::<String,_>("output_quantity"),"status":r.get::<String,_>("status"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"bill of material query failed")
    }
}

async fn create_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<BomInput>,
) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
    };
    if !valid_text(&input.code, 48)
        || !valid_text(&input.name, 180)
        || !valid_quantity(&input.output_quantity)
        || input.lines.is_empty()
        || input.lines.len() > 500
        || input.lines.iter().any(|l| {
            !valid_quantity(&l.quantity)
                || (!l.scrap_percent.is_empty() && !valid_nonnegative_percent(&l.scrap_percent))
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "BOM header and component lines are invalid",
        );
    }
    if input
        .lines
        .iter()
        .any(|l| l.component_item_id == input.output_item_id)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "BOM cannot directly consume its own output item",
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
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.boms.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let id = Uuid::new_v4();
    // Verify the output item belongs to this tenant before inserting the BOM.
    let output_exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true)")
        .bind(p.tenant_id).bind(input.output_item_id).fetch_one(&mut *tx).await;
    if !matches!(output_exists, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM output item is not active in this tenant",
        );
    }
    let inserted=sqlx::query("INSERT INTO bills_of_material(id,tenant_id,code,name,output_item_id,output_quantity,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim()).bind(input.output_item_id).bind(&input.output_quantity).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM code or output item violates tenant constraints",
        );
    }
    for (index, line) in input.lines.iter().enumerate() {
        let exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true)")
            .bind(p.tenant_id).bind(line.component_item_id).fetch_one(&mut *tx).await;
        if !matches!(exists, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "BOM component item is not active in this tenant",
            );
        }
        let scrap = if line.scrap_percent.is_empty() {
            "0"
        } else {
            line.scrap_percent.as_str()
        };
        if sqlx::query("INSERT INTO bill_of_material_lines(id,tenant_id,bom_id,line_number,component_item_id,quantity,scrap_percent) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind((index+1) as i32).bind(line.component_item_id).bind(&line.quantity).bind(scrap).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::CONFLICT,"BOM component line violates constraints");
        }
    }
    let body =
        json!({"id":id,"code":input.code.trim(),"status":"DRAFT","line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.bom.created",
        "bill_of_material",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "manufacturing.bom.created",
            "bill_of_material",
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
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn activate_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.activate").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
    };
    let request = json!({"action":"activate_bom","id":id});
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.boms.activate").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
    };
    // Serialize BOM activations within a tenant so concurrent activations cannot create a cycle.
    if sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text,0))")
        .bind(p.tenant_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "BOM activation lock unavailable",
        );
    }
    let bom=sqlx::query("SELECT status,output_item_id FROM bills_of_material WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let Ok(Some(bom)) = bom else {
        return domain::error_response(StatusCode::NOT_FOUND, "BOM not found");
    };
    if bom.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft BOMs can be activated");
    }
    let output_item_id: Uuid = bom.get("output_item_id");
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM bill_of_material_lines WHERE tenant_id=$1 AND bom_id=$2",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(count,Ok(n) if n>0) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM must contain at least one component",
        );
    }
    let inactive=sqlx::query_scalar::<_,bool>("SELECT NOT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true) OR EXISTS(SELECT 1 FROM bill_of_material_lines l JOIN inventory_items i ON i.tenant_id=l.tenant_id AND i.id=l.component_item_id WHERE l.tenant_id=$1 AND l.bom_id=$3 AND i.is_active=false)")
        .bind(p.tenant_id).bind(output_item_id).bind(id).fetch_one(&mut *tx).await;
    if !matches!(inactive, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM output or component item is inactive in this tenant",
        );
    }
    let has_cycle=sqlx::query_scalar::<_,bool>(
        "WITH RECURSIVE descendants(item_id,path) AS (
            SELECT l.component_item_id, ARRAY[l.component_item_id]::uuid[]
            FROM bill_of_material_lines l WHERE l.tenant_id=$1 AND l.bom_id=$2
            UNION ALL
            SELECT child.component_item_id, d.path || child.component_item_id
            FROM descendants d
            JOIN bills_of_material active_bom
              ON active_bom.tenant_id=$1 AND active_bom.output_item_id=d.item_id AND active_bom.status='ACTIVE'
            JOIN bill_of_material_lines child
              ON child.tenant_id=active_bom.tenant_id AND child.bom_id=active_bom.id
            WHERE NOT child.component_item_id=ANY(d.path)
        )
        SELECT EXISTS(SELECT 1 FROM descendants WHERE item_id=$3)"
    ).bind(p.tenant_id).bind(id).bind(output_item_id).fetch_one(&mut *tx).await;
    if !matches!(has_cycle, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM would create a circular manufacturing dependency",
        );
    }
    if sqlx::query("UPDATE bills_of_material SET status='ACTIVE' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "BOM activation failed");
    }
    let body = json!({"id":id,"status":"ACTIVE"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.bom.activated",
        "bill_of_material",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "manufacturing.bom.activated",
            "bill_of_material",
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 200, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

async fn list_work_orders(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.work_orders.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows=sqlx::query("SELECT id,order_number,bom_id,output_item_id,planned_quantity::text,completed_quantity::text,status,planned_start::text,planned_end::text FROM work_orders WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"order_number":r.get::<String,_>("order_number"),"bom_id":r.get::<Uuid,_>("bom_id"),"output_item_id":r.get::<Uuid,_>("output_item_id"),"planned_quantity":r.get::<String,_>("planned_quantity"),"completed_quantity":r.get::<String,_>("completed_quantity"),"status":r.get::<String,_>("status"),"planned_start":r.get::<Option<String>,_>("planned_start"),"planned_end":r.get::<Option<String>,_>("planned_end")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"work order query failed")
    }
}

async fn create_work_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<WorkOrderInput>,
) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
    };
    if !valid_text(&input.order_number, 48)
        || !valid_quantity(&input.planned_quantity)
        || input
            .planned_start
            .as_deref()
            .is_some_and(chrono_date_invalid)
        || input
            .planned_end
            .as_deref()
            .is_some_and(chrono_date_invalid)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "work order fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.work_orders.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let bom=sqlx::query("SELECT output_item_id,status FROM bills_of_material WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(input.bom_id).fetch_optional(&mut *tx).await;
    let Ok(Some(bom)) = bom else {
        return domain::error_response(StatusCode::CONFLICT, "BOM not found in this tenant");
    };
    if bom.get::<Uuid, _>("output_item_id") != input.output_item_id
        || bom.get::<String, _>("status") != "ACTIVE"
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "work order requires an active matching BOM",
        );
    }
    let id = Uuid::new_v4();
    let inserted=sqlx::query("INSERT INTO work_orders(id,tenant_id,order_number,bom_id,output_item_id,planned_quantity,planned_start,planned_end,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,$8::date,$9)")
        .bind(id).bind(p.tenant_id).bind(input.order_number.trim()).bind(input.bom_id).bind(input.output_item_id).bind(&input.planned_quantity)
        .bind(input.planned_start.as_deref()).bind(input.planned_end.as_deref()).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "work order number or dates violate tenant constraints",
        );
    }
    let body = json!({"id":id,"order_number":input.order_number.trim(),"status":"PLANNED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.work_order.created",
        "work_order",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "manufacturing.work_order.created",
            "work_order",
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
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn release_work_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.release").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "valid Idempotency-Key required",
            );
        }
    };
    let request = json!({"action":"release_work_order","id":id});
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "manufacturing.work_orders.release").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    let idem = match replay(claim) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let row = sqlx::query("SELECT status FROM work_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    let Ok(Some(row)) = row else {
        return domain::error_response(StatusCode::NOT_FOUND, "work order not found");
    };
    if row.get::<String, _>("status") != "PLANNED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only planned work orders can be released",
        );
    }
    if sqlx::query("UPDATE work_orders SET status='RELEASED' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "work order release failed",
        );
    }
    let body = json!({"id":id,"status":"RELEASED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.work_order.released",
        "work_order",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            p.tenant_id,
            "manufacturing.work_order.released",
            "work_order",
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 200, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

async fn list_outbox(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match pool(&state).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let principal = match actor(&headers, &pool, "integrations.outbox.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&headers, &mut tx, "integrations.outbox.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows=sqlx::query("SELECT id,event_type,aggregate_type,aggregate_id,payload,occurred_at::text,attempts,last_error FROM integration_outbox WHERE tenant_id=$1 AND published_at IS NULL ORDER BY available_at,occurred_at LIMIT 100")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"event_type":r.get::<String,_>("event_type"),"aggregate_type":r.get::<String,_>("aggregate_type"),"aggregate_id":r.get::<Uuid,_>("aggregate_id"),"payload":r.get::<Value,_>("payload"),"occurred_at":r.get::<String,_>("occurred_at"),"attempts":r.get::<i32,_>("attempts"),"last_error":r.get::<Option<String>,_>("last_error")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"outbox query failed")
    }
}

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
fn valid_nonnegative_percent(value: &str) -> bool {
    value
        .parse::<f64>()
        .is_ok_and(|n| n.is_finite() && (0.0..=100.0).contains(&n))
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_nonpositive_or_exponent_quantities() {
        assert!(valid_quantity("1.2500"));
        assert!(!valid_quantity("0"));
        assert!(!valid_quantity("-1"));
        assert!(!valid_quantity("1e3"));
        assert!(!valid_quantity("1.00000"));
    }
    #[test]
    fn validates_iso_date_and_timestamp_shapes() {
        assert!(!chrono_date_invalid("2026-12-03"));
        assert!(chrono_date_invalid("03-12-2026"));
        assert!(!chrono_timestamp_invalid("2026-12-03T10:30:00Z"));
        assert!(chrono_timestamp_invalid("not-a-time"));
    }
}

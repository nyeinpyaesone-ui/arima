//! Manufacturing execution extensions: production runs and machine status.
//!
//! BOM and work-order lifecycle routes remain in `erp_extensions`; this module
//! records production-run history and append-only machine status events. Each
//! mutation is tenant-scoped, permission-checked, idempotent, audited and emits
//! a transactional outbox event in the same transaction.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

use crate::{AppState, domain};

use crate::validation::{nonnegative_decimal, valid_text};

#[derive(Debug, Deserialize, Serialize)]
struct CreateProductionRunInput {
    work_order_id: Uuid,
    start_time: String,
    end_time: Option<String>,
    actual_quantity: Option<String>,
    scrap_quantity: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct RecordMachineStatusInput {
    machine_id: String,
    status: String,
    note: Option<String>,
}

fn timestamp_invalid(value: &str) -> bool {
    value.len() < 20
        || !value.contains('T')
        || !(value.ends_with('Z')
            || value.contains('+')
            || value.rfind('-').is_some_and(|index| index > 10))
}

fn valid_machine_status(value: &str) -> bool {
    matches!(
        value,
        "RUNNING" | "IDLE" | "MAINTENANCE" | "OFFLINE" | "FAULT"
    )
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

async fn enqueue_outbox(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO integration_outbox
            (id, tenant_id, event_type, aggregate_type, aggregate_id, payload)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(event_type)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn production_run_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "work_order_id": row.get::<Uuid, _>("work_order_id"),
        "start_time": row.get::<String, _>("start_time"),
        "end_time": row.get::<Option<String>, _>("end_time"),
        "actual_quantity": row.get::<String, _>("actual_quantity"),
        "scrap_quantity": row.get::<String, _>("scrap_quantity"),
        "notes": row.get::<String, _>("notes"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    })
}

fn machine_status_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "machine_id": row.get::<String, _>("machine_id"),
        "status": row.get::<String, _>("status"),
        "note": row.get::<String, _>("note"),
        "recorded_by": row.get::<Uuid, _>("recorded_by"),
        "recorded_at": row.get::<String, _>("recorded_at")
    })
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/manufacturing/production-runs",
            get(list_production_runs).post(create_production_run),
        )
        .route(
            "/manufacturing/production-runs/{run_id}",
            get(get_production_run),
        )
        .route(
            "/manufacturing/machine-status",
            get(list_machine_status).post(record_machine_status),
        )
}

async fn list_production_runs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(
        &headers,
        &pool,
        "manufacturing.production_runs.read",
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "manufacturing.production_runs.read") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let rows = match sqlx::query(
        "SELECT id, work_order_id, start_time::text AS start_time, end_time::text AS end_time,
                actual_quantity::text AS actual_quantity,
                scrap_quantity::text AS scrap_quantity, notes, created_by,
                created_at::text AS created_at
           FROM production_runs
          WHERE tenant_id = $1
          ORDER BY start_time DESC, created_at DESC, id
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
                "production run query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(production_run_json).collect())).into_response()
}

async fn get_production_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(
        &headers,
        &pool,
        "manufacturing.production_runs.read",
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "manufacturing.production_runs.read") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let row = match sqlx::query(
        "SELECT id, work_order_id, start_time::text AS start_time, end_time::text AS end_time,
                actual_quantity::text AS actual_quantity,
                scrap_quantity::text AS scrap_quantity, notes, created_by,
                created_at::text AS created_at
           FROM production_runs
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "production run not found");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "production run query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(production_run_json(&row)).into_response()
}

async fn create_production_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateProductionRunInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "manufacturing.production_runs.create")
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let start_time = input.start_time.trim();
    let end_time = input.end_time.as_deref().map(str::trim);
    let actual_quantity = input
        .actual_quantity
        .as_deref()
        .map(str::trim)
        .unwrap_or("0");
    let scrap_quantity = input
        .scrap_quantity
        .as_deref()
        .map(str::trim)
        .unwrap_or("0");
    let notes = input.notes.as_deref().map(str::trim).unwrap_or("");
    if timestamp_invalid(start_time)
        || end_time.is_some_and(timestamp_invalid)
        || !nonnegative_decimal(actual_quantity)
        || !nonnegative_decimal(scrap_quantity)
        || notes.chars().count() > 1000
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "production run fields are invalid",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "manufacturing.production_runs.create") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let ordering = sqlx::query_scalar::<_, bool>(
        "SELECT $1::timestamptz IS NOT NULL
            AND ($2::timestamptz IS NULL OR $2::timestamptz >= $1::timestamptz)",
    )
    .bind(start_time)
    .bind(end_time)
    .fetch_one(&mut *tx)
    .await;
    match ordering {
        Ok(true) => {}
        Ok(false) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "end_time must not precede start_time",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "production run timestamps are invalid",
            );
        }
    }
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let work_order = match sqlx::query(
        "SELECT status FROM work_orders
          WHERE tenant_id = $1 AND id = $2
          FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.work_order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "work order not found in this tenant",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "work order query failed",
            );
        }
    };
    if !matches!(
        work_order.get::<String, _>("status").as_str(),
        "RELEASED" | "IN_PROGRESS"
    ) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "work order must be released before production",
        );
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO production_runs
            (id, tenant_id, work_order_id, start_time, end_time, actual_quantity,
             scrap_quantity, notes, created_by)
         VALUES ($1, $2, $3, $4::timestamptz, $5::timestamptz, $6::numeric,
                 $7::numeric, $8, $9)
         RETURNING id, work_order_id, start_time::text AS start_time,
                   end_time::text AS end_time,
                   actual_quantity::text AS actual_quantity,
                   scrap_quantity::text AS scrap_quantity, notes, created_by,
                   created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(input.work_order_id)
    .bind(start_time)
    .bind(end_time)
    .bind(actual_quantity)
    .bind(scrap_quantity)
    .bind(notes)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(
                db_error_status(&error),
                "production run could not be recorded",
            );
        }
    };
    let body = production_run_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "manufacturing.production_run.recorded",
        "production_run",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "manufacturing.production_run.recorded",
            "production_run",
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

async fn list_machine_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "manufacturing.machine_status.read").await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "manufacturing.machine_status.read") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let rows = match sqlx::query(
        "SELECT id, machine_id, status, note, recorded_by,
                recorded_at::text AS recorded_at
           FROM machine_status_events
          WHERE tenant_id = $1
          ORDER BY recorded_at DESC, id DESC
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
                "machine status query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(machine_status_json).collect())).into_response()
}

async fn record_machine_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<RecordMachineStatusInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(
        &headers,
        &pool,
        "manufacturing.machine_status.write",
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let machine_id = input.machine_id.trim();
    let status = input.status.trim().to_ascii_uppercase();
    let note = input.note.as_deref().map(str::trim).unwrap_or("");
    if !valid_text(machine_id, 64) || !valid_machine_status(&status) || note.chars().count() > 500 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "machine status fields are invalid",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "manufacturing.machine_status.write") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO machine_status_events
            (id, tenant_id, machine_id, status, note, recorded_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, machine_id, status, note, recorded_by,
                   recorded_at::text AS recorded_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(machine_id)
    .bind(&status)
    .bind(note)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(
                db_error_status(&error),
                "machine status could not be recorded",
            );
        }
    };
    let body = machine_status_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "manufacturing.machine_status.recorded",
        "machine_status_event",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "manufacturing.machine_status.recorded",
            "machine_status_event",
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{Router, http::Method};
    use sqlx::PgPool;

    #[test]
    fn validates_timestamps_machine_status_and_decimals() {
        assert!(!timestamp_invalid("2026-12-30T08:00:00Z"));
        assert!(!timestamp_invalid("2026-12-30T08:00:00+06:30"));
        assert!(timestamp_invalid("2026-12-30 08:00:00"));
        assert!(timestamp_invalid("not-a-timestamp"));
        assert!(valid_machine_status("MAINTENANCE"));
        assert!(!valid_machine_status("BROKEN"));
        assert!(nonnegative_decimal("0"));
        assert!(nonnegative_decimal("12.5000"));
        assert!(!nonnegative_decimal("-0.5"));
        assert!(!nonnegative_decimal("1e2"));
    }

    async fn seed_released_work_order(admin: &PgPool, tenant: Uuid, user: Uuid) -> Uuid {
        let mut tx = admin.begin().await.expect("begin work order fixture");
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await
            .expect("set tenant for work order fixture");
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom)
             VALUES ($1, $2, $3, 'Manufactured item', 'EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("MFG-{}", item.simple()))
        .execute(&mut *tx)
        .await
        .expect("seed inventory item");
        let bom = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO bills_of_material
                (id, tenant_id, code, name, output_item_id, output_quantity, status, created_by)
             VALUES ($1, $2, $3, 'Fixture BOM', $4, 1, 'ACTIVE', $5)",
        )
        .bind(bom)
        .bind(tenant)
        .bind(format!("BOM-{}", bom.simple()))
        .bind(item)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("seed bill of material");
        let work_order = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO work_orders
                (id, tenant_id, order_number, bom_id, output_item_id,
                 planned_quantity, status, created_by)
             VALUES ($1, $2, $3, $4, $5, 10, 'RELEASED', $6)",
        )
        .bind(work_order)
        .bind(tenant)
        .bind(format!("WO-{}", work_order.simple()))
        .bind(bom)
        .bind(item)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("seed released work order");
        tx.commit().await.expect("commit work order fixture");
        work_order
    }

    #[tokio::test]
    async fn manufacturing_routes_are_idempotent_scoped_and_audited() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "manufacturing",
            &[
                "manufacturing.production_runs.read",
                "manufacturing.production_runs.create",
                "manufacturing.machine_status.read",
                "manufacturing.machine_status.write",
            ],
        )
        .await;
        let denied = seed_identity(
            &admin,
            "manufacturing-denied",
            &["manufacturing.machine_status.read"],
        )
        .await;
        let foreign = seed_identity(
            &admin,
            "manufacturing-foreign",
            &[
                "manufacturing.production_runs.read",
                "manufacturing.machine_status.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let work_order = seed_released_work_order(&admin, tenant, user).await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        crate::auth::test_select_issuer(&identity.issuer).await;
        let run_payload = json!({
            "work_order_id": work_order,
            "start_time": "2026-12-30T08:00:00Z",
            "end_time": "2026-12-30T10:30:00Z",
            "actual_quantity": "4.5000",
            "scrap_quantity": "0.2500",
            "notes": "First shift"
        });
        let run_key = format!("mfg-run-key-{}", Uuid::new_v4());
        let (status, created_run) = send_json(
            &app,
            Method::POST,
            "/manufacturing/production-runs",
            &identity.token,
            Some(&run_key),
            Some(run_payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created_run}");
        assert_eq!(created_run["actual_quantity"], "4.5000");
        let run_id = created_run["id"].as_str().expect("production run id");

        let (replay_status, replay_body) = send_json(
            &app,
            Method::POST,
            "/manufacturing/production-runs",
            &identity.token,
            Some(&run_key),
            Some(run_payload),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay_body, created_run);

        let (bad_time_status, bad_time_body) = send_json(
            &app,
            Method::POST,
            "/manufacturing/production-runs",
            &identity.token,
            Some(&format!("mfg-bad-key-{}", Uuid::new_v4())),
            Some(json!({
                "work_order_id": work_order,
                "start_time": "2026-12-30T10:30:00Z",
                "end_time": "2026-12-30T08:00:00Z",
                "actual_quantity": "1"
            })),
        )
        .await;
        assert_eq!(bad_time_status, StatusCode::BAD_REQUEST);
        assert_eq!(
            bad_time_body["detail"],
            "end_time must not precede start_time"
        );

        let (status, created_machine) = send_json(
            &app,
            Method::POST,
            "/manufacturing/machine-status",
            &identity.token,
            Some(&format!("mfg-machine-key-{}", Uuid::new_v4())),
            Some(json!({
                "machine_id": "PRESS-01",
                "status": "running",
                "note": "Warm-up complete"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created_machine}");
        assert_eq!(created_machine["status"], "RUNNING");

        let (list_status, listed) = send_json(
            &app,
            Method::GET,
            "/manufacturing/production-runs",
            &identity.token,
            None,
            None,
        )
        .await;
        assert_eq!(list_status, StatusCode::OK);
        assert_eq!(listed.as_array().map(Vec::len), Some(1));

        crate::auth::test_select_issuer(&denied.issuer).await;
        let (denied_status, denied_body) = send_json(
            &app,
            Method::POST,
            "/manufacturing/machine-status",
            &denied.token,
            Some("mfg-denied-key-0001"),
            Some(json!({"machine_id": "PRESS-01", "status": "OFFLINE"})),
        )
        .await;
        assert_eq!(denied_status, StatusCode::FORBIDDEN);
        assert_eq!(denied_body["detail"], "permission denied");

        crate::auth::test_select_issuer(&foreign.issuer).await;
        let (foreign_status, _) = send_json(
            &app,
            Method::GET,
            &format!("/manufacturing/production-runs/{run_id}"),
            &foreign.token,
            None,
            None,
        )
        .await;
        assert_eq!(foreign_status, StatusCode::NOT_FOUND);

        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM integration_outbox
              WHERE tenant_id = $1 AND event_type LIKE 'manufacturing.%'",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count manufacturing outbox events");
        assert_eq!(outbox_count, 2);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
              WHERE tenant_id = $1 AND action LIKE 'manufacturing.%'",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count manufacturing audit events");
        assert_eq!(audit_count, 2);

        identity.finish().await;
        denied.finish().await;
        foreign.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

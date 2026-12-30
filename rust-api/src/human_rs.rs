//! People directory extensions: employee detail and department records.
//!
//! Employee list/create and attendance remain in `erp_extensions`; this module
//! adds a read-only employee detail route and tenant-scoped department records.
//! Every mutation is permission-checked, idempotent, audited and emits a
//! transactional outbox event in the same transaction.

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

use crate::{AppState, domain};

use crate::validation::valid_text;

#[derive(Debug, Deserialize, Serialize)]
struct CreateDepartmentInput {
    name: String,
    description: Option<String>,
    parent_department_id: Option<Uuid>,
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

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/people/employees/{employee_id}", get(get_employee))
        .route(
            "/people/departments",
            get(list_departments).post(create_department),
        )
        .route("/people/departments/{department_id}", get(get_department))
}

async fn get_employee(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(employee_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "people.employees.read").await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "people.employees.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, employee_number, first_name, last_name, email, phone, department,
                job_title, employment_status, hire_date::text AS hire_date,
                created_at::text AS created_at
           FROM employees
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(employee_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "employee not found"),
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "employee query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "employee_number": row.get::<String, _>("employee_number"),
        "first_name": row.get::<String, _>("first_name"),
        "last_name": row.get::<String, _>("last_name"),
        "email": row.get::<Option<String>, _>("email"),
        "phone": row.get::<Option<String>, _>("phone"),
        "department": row.get::<Option<String>, _>("department"),
        "job_title": row.get::<Option<String>, _>("job_title"),
        "employment_status": row.get::<String, _>("employment_status"),
        "hire_date": row.get::<String, _>("hire_date"),
        "created_at": row.get::<String, _>("created_at")
    }))
    .into_response()
}

async fn list_departments(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "people.departments.read").await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "people.departments.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, name, description, parent_department_id, created_by,
                created_at::text AS created_at
           FROM departments
          WHERE tenant_id = $1
          ORDER BY name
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
                "department query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    let body: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "name": row.get::<String, _>("name"),
                "description": row.get::<String, _>("description"),
                "parent_department_id": row.get::<Option<Uuid>, _>("parent_department_id"),
                "created_by": row.get::<Uuid, _>("created_by"),
                "created_at": row.get::<String, _>("created_at")
            })
        })
        .collect();
    Json(Value::Array(body)).into_response()
}

async fn create_department(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateDepartmentInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "people.departments.create").await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = input.name.trim();
    let description = input.description.as_deref().unwrap_or("").trim();
    if !valid_text(name, 100) || description.len() > 500 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "department name and description are invalid",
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
    let principal = match domain::authorize_principal(&principal, "people.departments.create") {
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
    if let Some(parent_id) = input.parent_department_id {
        let parent_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM departments WHERE tenant_id = $1 AND id = $2)",
        )
        .bind(principal.tenant_id)
        .bind(parent_id)
        .fetch_one(&mut *tx)
        .await;
        if !matches!(parent_exists, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "parent department not found in this tenant",
            );
        }
    }
    let id = Uuid::new_v4();
    let created_at = match sqlx::query(
        "INSERT INTO departments
            (id, tenant_id, name, description, parent_department_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(name)
    .bind(description)
    .bind(input.parent_department_id)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row.get::<String, _>("created_at"),
        Err(error) => {
            return domain::error_response(
                db_error_status(&error),
                "department could not be created",
            );
        }
    };
    let body = json!({
        "id": id,
        "name": name,
        "description": description,
        "parent_department_id": input.parent_department_id,
        "created_by": principal.user_id,
        "created_at": created_at
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "people.department.created",
        "department",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "people.department.created",
            "department",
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

async fn get_department(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(department_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "people.departments.read").await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "people.departments.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, name, description, parent_department_id, created_by,
                created_at::text AS created_at
           FROM departments
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(department_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "department not found"),
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "department query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "description": row.get::<String, _>("description"),
        "parent_department_id": row.get::<Option<Uuid>, _>("parent_department_id"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{Router, http::Method};

    #[tokio::test]
    async fn department_create_is_idempotent_and_tenant_scoped() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "people-departments",
            &["people.departments.read", "people.departments.create"],
        )
        .await;
        let foreign = seed_identity(
            &admin,
            "people-departments-foreign",
            &["people.departments.read"],
        )
        .await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let payload = json!({
            "name": "Operations",
            "description": "Operations team",
            "parent_department_id": null
        });
        let key = format!("people-dept-key-{}", Uuid::new_v4());
        crate::auth::test_select_issuer(&identity.issuer).await;
        let (status, created) = send_json(
            &app,
            Method::POST,
            "/people/departments",
            &identity.token,
            Some(&key),
            Some(payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let department_id = created["id"].as_str().expect("department id");
        assert_eq!(created["name"], "Operations");

        let (replay_status, replay) = send_json(
            &app,
            Method::POST,
            "/people/departments",
            &identity.token,
            Some(&key),
            Some(payload),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay, created);

        crate::auth::test_select_issuer(&foreign.issuer).await;
        let (foreign_status, _) = send_json(
            &app,
            Method::GET,
            &format!("/people/departments/{department_id}"),
            &foreign.token,
            None,
            None,
        )
        .await;
        assert_eq!(foreign_status, StatusCode::NOT_FOUND);

        crate::auth::test_select_issuer(&identity.issuer).await;
        let (list_status, listed) = send_json(
            &app,
            Method::GET,
            "/people/departments",
            &identity.token,
            None,
            None,
        )
        .await;
        assert_eq!(list_status, StatusCode::OK);
        assert!(listed.as_array().is_some_and(|rows| !rows.is_empty()));

        // A caller without the create permission must be denied before any write.
        let denied = seed_identity(
            &admin,
            "people-departments-denied",
            &["people.departments.read"],
        )
        .await;
        crate::auth::test_select_issuer(&denied.issuer).await;
        let (denied_status, denied_body) = send_json(
            &app,
            Method::POST,
            "/people/departments",
            &denied.token,
            Some("people-dept-denied-key"),
            Some(json!({"name": "Denied"})),
        )
        .await;
        assert_eq!(denied_status, StatusCode::FORBIDDEN);
        assert_eq!(denied_body["detail"], "permission denied");

        for id in [identity, foreign, denied] {
            id.finish().await;
        }
        admin.close().await;
        runtime.close().await;
    }
}

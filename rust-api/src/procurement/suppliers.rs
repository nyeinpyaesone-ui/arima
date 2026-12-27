use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

use super::{SupplierInput, idempotency_key};

pub(super) async fn list_suppliers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let principal = match domain::authorize(&headers, &pool, "procurement.suppliers.read").await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "procurement.suppliers.read") {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows = sqlx::query("SELECT id,code,name,email,tax_identifier,is_active FROM suppliers WHERE tenant_id=$1 ORDER BY code LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|row| json!({
            "id": row.get::<Uuid,_>("id"), "code": row.get::<String,_>("code"),
            "name": row.get::<String,_>("name"), "email": row.get::<Option<String>,_>("email"),
            "tax_identifier": row.get::<Option<String>,_>("tax_identifier"),
            "is_active": row.get::<bool,_>("is_active")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

pub(super) async fn create_supplier(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<SupplierInput>,
) -> impl IntoResponse {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let principal = match domain::authorize(&headers, &pool, "procurement.suppliers.create").await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "Idempotency-Key required").into_response();
        }
    };
    let code_length = input.code.trim().chars().count();
    if code_length == 0 || code_length > 40 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "supplier code must be 1..=40 characters",
        )
        .into_response();
    }
    let name_length = input.name.trim().chars().count();
    if name_length == 0 || name_length > 180 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "supplier name must be 1..=180 characters",
        )
        .into_response();
    }
    if input
        .tax_identifier
        .as_ref()
        .is_some_and(|value| value.chars().count() > 80)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "supplier tax identifier must be at most 80 characters",
        )
        .into_response();
    }
    let request = json!({"code":input.code,"name":input.name,"email":input.email,"tax_identifier":input.tax_identifier});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "procurement.suppliers.create") {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => {
            return domain::error_response(status, "idempotency conflict").into_response();
        }
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        )
        .into_response();
    };
    let id = Uuid::new_v4();
    let result = sqlx::query("INSERT INTO suppliers(id,tenant_id,code,name,email,tax_identifier) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(principal.tenant_id).bind(input.code.trim()).bind(input.name.trim())
        .bind(input.email.as_deref()).bind(input.tax_identifier.as_deref()).execute(&mut *tx).await;
    if result.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "supplier code already exists or data is invalid",
        )
        .into_response();
    }
    let response = json!({"id":id,"code":input.code,"name":input.name,"is_active":true});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier.created",
        "supplier",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, response.clone())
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

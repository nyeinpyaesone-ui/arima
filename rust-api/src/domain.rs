use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{
    auth::{self, Principal},
    contract,
};

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn normalize_idempotency_key(key: &str) -> Option<&str> {
    let key = key.trim();
    (8..=200).contains(&key.len()).then_some(key)
}

/// Extract and normalize the `Idempotency-Key` header.
pub fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .and_then(normalize_idempotency_key)
        .ok_or(StatusCode::BAD_REQUEST)
}

/// Extract the `Idempotency-Key` header for a handler, preserving the route's
/// existing validation detail in the contract error response.
pub fn require_idempotency_key<'a>(
    headers: &'a HeaderMap,
    detail: &'static str,
) -> Result<&'a str, Response> {
    idempotency_key(headers).map_err(|status| error_response(status, detail))
}

pub enum IdempotencyResult {
    New(Uuid),
    Replay(u16, Value),
}

impl IdempotencyResult {
    /// Return the new claim id, or the replay response for an existing claim.
    pub fn into_new_id(self) -> Result<Uuid, Response> {
        match self {
            Self::New(id) => Ok(id),
            Self::Replay(status, body) => Err((
                StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
                Json(body),
            )
                .into_response()),
        }
    }
}

pub async fn authorize(
    headers: &HeaderMap,
    pool: &sqlx::PgPool,
    permission: &str,
) -> Result<Principal, StatusCode> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let principal = auth::authenticate(token, pool)
        .await
        .map_err(|error| match error {
            auth::AuthError::Configuration | auth::AuthError::Database => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            auth::AuthError::InvalidToken => StatusCode::UNAUTHORIZED,
        })?;
    authorize_principal(&principal, permission)
}

fn auth_error_detail(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => "invalid access token",
        StatusCode::FORBIDDEN => "permission denied",
        StatusCode::SERVICE_UNAVAILABLE => "identity service unavailable",
        _ => "authorization failed",
    }
}

/// Authenticate and authorize a request, returning a contract error response
/// with authentication-specific details.
pub async fn require_principal(
    headers: &HeaderMap,
    pool: &sqlx::PgPool,
    permission: &str,
) -> Result<Principal, Response> {
    authorize(headers, pool, permission)
        .await
        .map_err(|status| error_response(status, auth_error_detail(status)))
}

/// Check a permission against an already-authenticated principal.
///
/// Token verification (including any OIDC JWKS network fetch) and identity
/// loading must happen before a caller opens a database transaction or request
/// handler gate; this helper is pure CPU so re-checking inside an open
/// transaction can never hold a pooled connection across network I/O.
pub fn authorize_principal(
    principal: &Principal,
    permission: &str,
) -> Result<Principal, StatusCode> {
    if principal
        .permissions
        .iter()
        .any(|v| v == permission || v == "admin:*")
    {
        Ok(principal.clone())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub async fn set_tenant(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Shared wrapper over `contract::error_response` so modules do not each
/// redeclare the same one-line helper.
pub(crate) fn error_response(status: StatusCode, detail: &'static str) -> Response {
    contract::error_response(status, detail)
}

/// Return a cloned database pool for a handler, or the standard unavailable
/// response when the application was started without a database pool.
pub(crate) fn require_database(state: &crate::AppState) -> Result<PgPool, Response> {
    state
        .database
        .clone()
        .ok_or_else(|| error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"))
}

/// Begin a tenant-scoped transaction and preserve the failure detail for
/// callers that distinguish connection failure from tenant-context failure.
pub async fn begin_tenant_detailed(
    pool: &PgPool,
    tenant: Uuid,
) -> Result<Transaction<'_, Postgres>, (StatusCode, &'static str)> {
    let mut tx = pool.begin().await.map_err(|err| {
        eprintln!("begin_tenant pool.begin failed: {err:?}");
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    })?;
    set_tenant(&mut tx, tenant).await.map_err(|err| {
        eprintln!("set_tenant failed: {err:?}");
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "tenant context unavailable",
        )
    })?;
    Ok(tx)
}

/// Begin a tenant-scoped transaction. Extracted once because every module
/// repeated `pool.begin()` + `set_tenant()` + `SERVICE_UNAVAILABLE` mapping.
pub async fn begin_tenant(
    pool: &PgPool,
    tenant: Uuid,
) -> Result<Transaction<'_, Postgres>, StatusCode> {
    begin_tenant_detailed(pool, tenant)
        .await
        .map_err(|(status, _)| status)
}

pub async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    actor: Uuid,
    action: &str,
    entity: &str,
    id: Uuid,
    data: Value,
) -> Result<(), sqlx::Error> {
    let request_id = crate::request_context::current_request_id();
    sqlx::query("INSERT INTO audit_events (id,tenant_id,actor_user_id,action,entity_type,entity_id,request_id,event_data) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(Uuid::new_v4()).bind(tenant).bind(actor).bind(action).bind(entity).bind(id.to_string()).bind(request_id).bind(data)
        .execute(&mut **tx).await?;
    Ok(())
}

pub async fn claim_idempotency(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    key: &str,
    request: &Value,
) -> Result<IdempotencyResult, StatusCode> {
    // Normalize once so whitespace variants cannot bypass tenant-scoped idempotency.
    let key = normalize_idempotency_key(key).ok_or(StatusCode::BAD_REQUEST)?;
    let encoded = serde_json::to_vec(request).map_err(|_| StatusCode::BAD_REQUEST)?;
    let hash = sha256_hex(&encoded);
    let id = Uuid::new_v4();
    let inserted = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO idempotency_keys(id,tenant_id,key,request_hash) VALUES($1,$2,$3,$4) ON CONFLICT(tenant_id,key) DO NOTHING RETURNING id"
    ).bind(id).bind(tenant).bind(key).bind(&hash).fetch_optional(&mut **tx).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if let Some(id) = inserted {
        return Ok(IdempotencyResult::New(id));
    }
    let row = sqlx::query("SELECT id,request_hash,response_status,response_body FROM idempotency_keys WHERE tenant_id=$1 AND key=$2 FOR UPDATE")
        .bind(tenant).bind(key).fetch_optional(&mut **tx).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?.ok_or(StatusCode::CONFLICT)?;
    let prior_hash: String = row
        .try_get("request_hash")
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if prior_hash != hash {
        return Err(StatusCode::CONFLICT);
    }
    let status: Option<i32> = row
        .try_get("response_status")
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let body: Option<Value> = row
        .try_get("response_body")
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match (status, body) {
        (Some(status), Some(body)) => Ok(IdempotencyResult::Replay(status as u16, body)),
        _ => Err(StatusCode::CONFLICT),
    }
}

/// Claim an idempotency key for an HTTP handler.
///
/// Returns the new claim id, or a `Response` containing either the stored
/// replay or the contract error for a claim conflict/failure.
pub async fn claim_idempotency_or_replay(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    key: &str,
    request: &Value,
) -> Result<Uuid, Response> {
    claim_idempotency(tx, tenant, key, request)
        .await
        .map_err(|status| error_response(status, "idempotency conflict"))?
        .into_new_id()
}

pub async fn complete_idempotency(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    status: u16,
    body: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE idempotency_keys SET response_status=$2,response_body=$3 WHERE id=$1")
        .bind(id)
        .bind(i32::from(status))
        .bind(body)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Map a PostgreSQL SQLSTATE code to the shared HTTP error status.
fn db_error_code_status(code: Option<&str>) -> StatusCode {
    match code {
        Some(code) if code.starts_with("22") => StatusCode::BAD_REQUEST,
        Some("23505") => StatusCode::CONFLICT,
        Some("23502" | "23503" | "23514" | "P0001") => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Map a database error to the shared HTTP error status without leaking SQL text.
pub(crate) fn db_error_status(error: &sqlx::Error) -> StatusCode {
    match error {
        sqlx::Error::Database(db) => db_error_code_status(db.code().as_deref()),
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn db_error_code_status_maps_sqlstates_to_http_status() {
        use axum::http::StatusCode;
        assert_eq!(
            super::db_error_code_status(Some("22001")),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            super::db_error_code_status(Some("22P02")),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            super::db_error_code_status(Some("23505")),
            StatusCode::CONFLICT
        );
        assert_eq!(
            super::db_error_code_status(Some("23502")),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            super::db_error_code_status(Some("23503")),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            super::db_error_code_status(Some("23514")),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            super::db_error_code_status(Some("P0001")),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            super::db_error_code_status(Some("08006")),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            super::db_error_code_status(None),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    use super::*;
    use sqlx::postgres::PgPoolOptions;
    use std::env;

    #[test]
    fn sha256_hex_matches_known_answer_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sha256_hex(b"abc").len(), 64);
    }

    #[test]
    fn idempotency_key_whitespace_is_normalized_and_length_checked() {
        assert_eq!(
            normalize_idempotency_key(" request-key-123 "),
            Some("request-key-123")
        );
        assert_eq!(normalize_idempotency_key(&"x".repeat(201)), None);
        assert_eq!(normalize_idempotency_key(""), None);
        assert_eq!(normalize_idempotency_key("short"), None);
        assert_eq!(normalize_idempotency_key("valid-key"), Some("valid-key"));
        assert_eq!(
            normalize_idempotency_key(&"x".repeat(200)).map(str::len),
            Some(200)
        );
        assert_eq!(normalize_idempotency_key("        "), None);
    }

    #[test]
    fn idempotency_key_header_is_extracted_trimmed_and_bounded() {
        let mut headers = HeaderMap::new();
        assert_eq!(idempotency_key(&headers), Err(StatusCode::BAD_REQUEST));

        headers.insert("idempotency-key", " request-key-123 ".parse().unwrap());
        assert_eq!(idempotency_key(&headers), Ok("request-key-123"));

        headers.insert("idempotency-key", "short".parse().unwrap());
        assert_eq!(idempotency_key(&headers), Err(StatusCode::BAD_REQUEST));

        headers.insert("idempotency-key", "x".repeat(201).parse().unwrap());
        assert_eq!(idempotency_key(&headers), Err(StatusCode::BAD_REQUEST));

        headers.insert(
            "idempotency-key",
            axum::http::HeaderValue::from_bytes(b"bad\xffkey").unwrap(),
        );
        assert_eq!(idempotency_key(&headers), Err(StatusCode::BAD_REQUEST));
    }

    #[tokio::test]
    async fn require_idempotency_key_preserves_route_detail() {
        let headers = HeaderMap::new();
        for detail in ["Idempotency-Key required", "valid Idempotency-Key required"] {
            let Err(response) = require_idempotency_key(&headers, detail) else {
                panic!("missing idempotency key must be rejected");
            };
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["detail"], detail);
        }
    }

    #[tokio::test]
    async fn require_database_returns_service_unavailable_without_a_pool() {
        let Err(response) = require_database(&crate::AppState::default()) else {
            panic!("missing database pool must be rejected");
        };
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["detail"], "database unavailable");
    }

    #[tokio::test]
    async fn idempotency_result_into_new_id_handles_new_and_replay() {
        let id = Uuid::new_v4();
        assert_eq!(IdempotencyResult::New(id).into_new_id().unwrap(), id);

        let replay = IdempotencyResult::Replay(201, serde_json::json!({"status":"created"}));
        let response = replay.into_new_id().unwrap_err();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({"status":"created"})
        );
    }

    #[test]
    fn auth_error_detail_maps_identity_statuses() {
        assert_eq!(
            auth_error_detail(StatusCode::UNAUTHORIZED),
            "invalid access token"
        );
        assert_eq!(
            auth_error_detail(StatusCode::FORBIDDEN),
            "permission denied"
        );
        assert_eq!(
            auth_error_detail(StatusCode::SERVICE_UNAVAILABLE),
            "identity service unavailable"
        );
    }

    #[tokio::test]
    async fn idempotency_replays_same_payload_and_rejects_key_reuse() {
        let url = env::var("ARIMA_DB_ADMIN_URL").expect("isolated admin database URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .unwrap();
        let tenant = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Idempotency test',$2)")
            .bind(tenant)
            .bind(format!("idempotency-{tenant}"))
            .execute(&pool)
            .await
            .unwrap();
        let request = serde_json::json!({"amount":"25.00","currency":"MMK"});
        let response = serde_json::json!({"id":Uuid::new_v4(),"status":"created"});
        let mut first = pool.begin().await.unwrap();
        set_tenant(&mut first, tenant).await.unwrap();
        let id = match claim_idempotency(&mut first, tenant, "rust-idempotency-test", &request)
            .await
            .unwrap()
        {
            IdempotencyResult::New(id) => id,
            IdempotencyResult::Replay(_, _) => panic!("first claim must be new"),
        };
        complete_idempotency(&mut first, id, 201, response.clone())
            .await
            .unwrap();
        first.commit().await.unwrap();

        let mut replay = pool.begin().await.unwrap();
        set_tenant(&mut replay, tenant).await.unwrap();
        match claim_idempotency(&mut replay, tenant, "rust-idempotency-test", &request)
            .await
            .unwrap()
        {
            IdempotencyResult::Replay(status, body) => {
                assert_eq!(status, 201);
                assert_eq!(body, response);
            }
            IdempotencyResult::New(_) => panic!("same request must replay"),
        }
        replay.rollback().await.unwrap();

        let mut conflict = pool.begin().await.unwrap();
        set_tenant(&mut conflict, tenant).await.unwrap();
        let changed = serde_json::json!({"amount":"26.00","currency":"MMK"});
        assert!(matches!(
            claim_idempotency(&mut conflict, tenant, "rust-idempotency-test", &changed).await,
            Err(StatusCode::CONFLICT)
        ));
        conflict.rollback().await.unwrap();
    }
}

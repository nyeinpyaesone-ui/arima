use axum::{
    http::{HeaderMap, StatusCode},
    response::Response,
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

pub enum IdempotencyResult {
    New(Uuid),
    Replay(u16, Value),
}

pub async fn authorize(
    headers: &HeaderMap,
    pool: &sqlx::PgPool,
    permission: &str,
) -> Result<Principal, StatusCode> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let p = auth::authenticate(token, pool).await.map_err(|e| match e {
        auth::AuthError::Configuration | auth::AuthError::Database => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        auth::AuthError::InvalidToken => StatusCode::UNAUTHORIZED,
    })?;
    if p.permissions
        .iter()
        .any(|v| v == permission || v == "admin:*")
    {
        Ok(p)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub async fn authorize_in_transaction(
    headers: &HeaderMap,
    tx: &mut Transaction<'_, Postgres>,
    permission: &str,
) -> Result<Principal, StatusCode> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let p = auth::authenticate_in_transaction(token, tx)
        .await
        .map_err(|e| match e {
            auth::AuthError::Configuration | auth::AuthError::Database => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            auth::AuthError::InvalidToken => StatusCode::UNAUTHORIZED,
        })?;
    if p.permissions
        .iter()
        .any(|v| v == permission || v == "admin:*")
    {
        Ok(p)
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

/// Begin a tenant-scoped transaction. Extracted once because every module
/// repeated `pool.begin()` + `set_tenant` + `SERVICE_UNAVAILABLE` mapping.
pub async fn begin_tenant(
    pool: &PgPool,
    tenant: Uuid,
) -> Result<Transaction<'_, Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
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

#[cfg(test)]
mod tests {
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
        assert_eq!(normalize_idempotency_key("  short "), None);
        assert_eq!(normalize_idempotency_key(&"x".repeat(201)), None);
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

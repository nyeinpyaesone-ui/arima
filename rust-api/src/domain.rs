use axum::http::{HeaderMap, StatusCode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::{self, Principal};

pub enum IdempotencyResult {
    New(Uuid),
    Replay(u16, Value),
}

pub async fn authorize(headers: &HeaderMap, pool: &sqlx::PgPool, permission: &str)
    -> Result<Principal, StatusCode>
{
    let token = headers.get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let p = auth::authenticate(token, pool).await.map_err(|e| match e {
        auth::AuthError::Configuration | auth::AuthError::Database => StatusCode::SERVICE_UNAVAILABLE,
        auth::AuthError::InvalidToken => StatusCode::UNAUTHORIZED,
    })?;
    if p.permissions.iter().any(|v| v == permission || v == "admin:*") {
        Ok(p)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub async fn set_tenant(tx: &mut Transaction<'_, Postgres>, tenant: Uuid)
    -> Result<(), sqlx::Error>
{
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string()).execute(&mut **tx).await?;
    Ok(())
}

pub async fn audit(
    tx: &mut Transaction<'_, Postgres>, tenant: Uuid, actor: Uuid,
    action: &str, entity: &str, id: Uuid, data: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO audit_events (id,tenant_id,actor_user_id,action,entity_type,entity_id,event_data) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(Uuid::new_v4()).bind(tenant).bind(actor).bind(action).bind(entity).bind(id.to_string()).bind(data)
        .execute(&mut **tx).await?;
    Ok(())
}

pub async fn claim_idempotency(
    tx: &mut Transaction<'_, Postgres>, tenant: Uuid, key: &str, request: &Value,
) -> Result<IdempotencyResult, StatusCode> {
    if key.trim().is_empty() || key.len() > 200 { return Err(StatusCode::BAD_REQUEST); }
    let encoded = serde_json::to_vec(request).map_err(|_| StatusCode::BAD_REQUEST)?;
    let hash = format!("{:x}", Sha256::digest(encoded));
    let id = Uuid::new_v4();
    let inserted = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO idempotency_keys(id,tenant_id,key,request_hash) VALUES($1,$2,$3,$4) ON CONFLICT(tenant_id,key) DO NOTHING RETURNING id"
    ).bind(id).bind(tenant).bind(key).bind(&hash).fetch_optional(&mut **tx).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if let Some(id) = inserted { return Ok(IdempotencyResult::New(id)); }
    let row = sqlx::query("SELECT id,request_hash,response_status,response_body FROM idempotency_keys WHERE tenant_id=$1 AND key=$2 FOR UPDATE")
        .bind(tenant).bind(key).fetch_optional(&mut **tx).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?.ok_or(StatusCode::CONFLICT)?;
    let prior_hash: String = sqlx::Row::try_get(&row, "request_hash").map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if prior_hash != hash { return Err(StatusCode::CONFLICT); }
    let status: Option<i32> = sqlx::Row::try_get(&row, "response_status").map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let body: Option<Value> = sqlx::Row::try_get(&row, "response_body").map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match (status, body) {
        (Some(status), Some(body)) => Ok(IdempotencyResult::Replay(status as u16, body)),
        _ => Err(StatusCode::CONFLICT),
    }
}

pub async fn complete_idempotency(
    tx: &mut Transaction<'_, Postgres>, id: Uuid, status: u16, body: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE idempotency_keys SET response_status=$2,response_body=$3 WHERE id=$1")
        .bind(id).bind(i32::from(status)).bind(body).execute(&mut **tx).await?;
    Ok(())
}

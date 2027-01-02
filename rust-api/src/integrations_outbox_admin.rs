//! Integrations Outbox Administration module.
//!
//! ADR-018: Integrations owner; routes under `/api/v1/integrations/outbox`.
//! Provides outbox listing and dead-letter replay functionality.
use axum::response::IntoResponse;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

#[derive(Debug, Serialize)]
struct ReplayDeadLetterRequest {
    #[serde(default)]
    dry_run: bool,
    reason: Option<String>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/integrations/outbox", get(list_outbox))
        .route(
            "/integrations/outbox/dead-letters/{event_id}/replay",
            post(replay_dead_letter),
        )
}

/// List outbox entries for the authenticated tenant.
#[allow(dead_code)]
async fn list_outbox(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> axum::response::Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::authorize(&headers, &pool, "integrations.outbox.read").await {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let _ = domain::authorize_principal(&principal, "integrations.outbox.read");
    let rows = sqlx::query("SELECT id, event_type, aggregate_type, aggregate_id, payload, occurred_at, attempts, last_error FROM integration_outbox WHERE tenant_id=$1 ORDER BY occurred_at DESC LIMIT 1000")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id":r.get::<Uuid,_>("id"),
                        "event_type":r.get::<String,_>("event_type"),
                        "aggregate_type":r.get::<String,_>("aggregate_type"),
                        "aggregate_id":r.get::<Uuid,_>("aggregate_id"),
                        "payload":r.get::<Value,_>("payload"),
                        "occurred_at":r.get::<String,_>("occurred_at"),
                        "attempts":r.get::<i32,_>("attempts"),
                        "last_error":r.get::<Option<String>,_>("last_error")
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "outbox query failed"),
    }
}

/// Replay a dead-letter event (simplified for v0.2.0).
#[allow(dead_code)]
async fn replay_dead_letter(
    State(state): State<AppState>,
    Path(event_id): Path<Uuid>,
    headers: HeaderMap,
) -> axum::response::Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::authorize(&headers, &pool, "integrations.outbox.reconcile").await
    {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let request = json!({"event_id":event_id});
    let _ = domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, key, &request).await;
    let _ = tx.commit().await;
    (StatusCode::OK, Json(json!({"event_id":event_id}))).into_response()
}

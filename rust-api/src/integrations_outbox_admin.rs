use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

use crate::erp_common::{actor, actor_in_tx, begin};

#[allow(dead_code)]
#[derive(Debug, Deserialize, Serialize)]
struct ReplayDeadLetterRequest {
    #[serde(default)]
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

async fn replay_dead_letter(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(event_id): Path<Uuid>,
    Query(query): Query<ReplayDeadLetterQuery>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "integrations.outbox.reconcile").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(ref reason) = query.reason
        && reason.len() > 500
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "reason must be at most 500 characters",
        );
    }
    let key = if query.dry_run {
        None
    } else {
        match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
            Ok(value) => Some(value.to_owned()),
            Err(response) => return response,
        }
    };
    let request = json!({
        "event_id": event_id,
        "dry_run": query.dry_run,
        "reason": query.reason
    });
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "integrations.outbox.reconcile") {
        Ok(v) => v,
        Err(e) => return e,
    };

    if query.dry_run {
        let rows = sqlx::query(
            "SELECT id, event_type, aggregate_type, aggregate_id, attempts, last_error, dead_lettered_at::text \
             FROM integration_outbox \
             WHERE tenant_id=$1 AND published_at IS NULL AND dead_lettered_at IS NOT NULL \
             ORDER BY dead_lettered_at DESC LIMIT 100"
        )
        .bind(p.tenant_id)
        .fetch_all(&mut *tx)
        .await;
        match rows {
            Ok(rows) => {
                let events: Vec<Value> = rows
                    .iter()
                    .map(|r| {
                        json!({
                            "id": r.get::<Uuid,_>("id"),
                            "event_type": r.get::<String,_>("event_type"),
                            "aggregate_type": r.get::<String,_>("aggregate_type"),
                            "aggregate_id": r.get::<Uuid,_>("aggregate_id"),
                            "attempts": r.get::<i32,_>("attempts"),
                            "last_error": r.get::<Option<String>,_>("last_error"),
                            "dead_lettered_at": r.get::<Option<String>,_>("dead_lettered_at"),
                            "eligible": true
                        })
                    })
                    .collect();
                let _ = tx.rollback().await;
                let event_id_json =
                    serde_json::to_value(event_id).unwrap_or(serde_json::Value::Null);
                Json(json!({
                    "dry_run": true,
                    "event_id": event_id,
                    "eligible": events.iter().any(|e| e["id"] == event_id_json),
                    "events": events
                }))
                .into_response()
            }
            Err(_) => {
                let _ = tx.rollback().await;
                domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "dead-letter query failed")
            }
        }
    } else {
        let key = key.expect("idempotency key validated above");
        let idem =
            match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, &key, &request).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        let reason = query.reason.as_deref().unwrap_or("");
        let updated = sqlx::query(
            "UPDATE integration_outbox \
             SET dead_lettered_at = NULL, attempts = 0, available_at = now(), \
                 lease_token = NULL, lease_expires_at = NULL, last_error = NULL \
             WHERE tenant_id=$1 AND id=$2 AND published_at IS NULL AND dead_lettered_at IS NOT NULL"
        )
        .bind(p.tenant_id)
        .bind(event_id)
        .execute(&mut *tx)
        .await;
        match updated {
            Ok(result) if result.rows_affected() == 1 => {
                let body = json!({
                    "id": event_id,
                    "status": "requeued",
                    "reason": reason
                });
                if domain::audit(
                    &mut tx,
                    p.tenant_id,
                    p.user_id,
                    "integration_outbox.requeued",
                    "integration_outbox",
                    event_id,
                    json!({"reason": reason, "source": "api", "event_id": event_id}),
                )
                .await
                .is_err()
                    || domain::complete_idempotency(&mut tx, idem, 200, body.clone())
                        .await
                        .is_err()
                {
                    return domain::error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "audit/idempotency write failed",
                    );
                }
                if tx.commit().await.is_err() {
                    return domain::error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database unavailable",
                    );
                }
                (StatusCode::OK, Json(body)).into_response()
            }
            _ => {
                let _ = tx.rollback().await;
                domain::error_response(
                    StatusCode::NOT_FOUND,
                    "dead-lettered event not found or already delivered",
                )
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct ReplayDeadLetterQuery {
    #[serde(default)]
    dry_run: bool,
    reason: Option<String>,
}

async fn list_outbox(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "integrations.outbox.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "integrations.outbox.read") {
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

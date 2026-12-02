use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{domain::{self, IdempotencyResult}, AppState};

#[derive(Deserialize)]
struct CloseSessionInput {
    closing_cash: String,
    note: Option<String>,
}

fn error(status: StatusCode, detail: &'static str) -> Response {
    (status, Json(json!({"detail": detail}))).into_response()
}

fn valid_amount(value: &str) -> bool {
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
        && fraction.is_none_or(|v| {
            !v.is_empty() && v.len() <= 4 && v.bytes().all(|b| b.is_ascii_digit())
        })
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn begin(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, StatusCode> {
    let mut tx = pool.begin().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/pos/sessions/{session_id}/close",
        post(close_session),
    )
}

async fn close_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<Uuid>,
    Json(input): Json<CloseSessionInput>,
) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "pos.sessions.close").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return error(status, "valid Idempotency-Key required"),
    };
    if !valid_amount(&input.closing_cash)
        || input.note.as_ref().is_some_and(|v| v.len() > 500)
    {
        return error(StatusCode::BAD_REQUEST, "closing_cash must be a non-negative decimal and note must be at most 500 characters");
    }

    let request = json!({
        "session_id": session_id,
        "closing_cash": input.closing_cash,
        "note": input.note,
    });
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return error(status, "database unavailable"),
    };
    let actor = match domain::authorize_in_transaction(
        &headers,
        &mut tx,
        "pos.sessions.close",
    )
    .await
    {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, actor.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return error(status, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idempotency_id) = claim else {
        unreachable!()
    };

    let session = sqlx::query(
        "SELECT status, opening_float::text FROM pos_sessions WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(session)) = session else {
        return error(StatusCode::NOT_FOUND, "POS session not found");
    };
    if session.get::<String, _>("status") != "OPEN" {
        return error(StatusCode::CONFLICT, "POS session is not open");
    }

    let unfinished = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM pos_sales WHERE tenant_id=$1 AND session_id=$2 AND status='DRAFT')          OR EXISTS (SELECT 1 FROM pos_tenders t JOIN pos_sales s ON s.tenant_id=t.tenant_id AND s.id=t.sale_id          WHERE t.tenant_id=$1 AND s.session_id=$2 AND t.status='PENDING')",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(unfinished, Ok(false)) {
        return error(StatusCode::CONFLICT, "session has draft sales or pending tenders");
    }

    let totals = sqlx::query(
        "SELECT (            $3::numeric            + COALESCE((SELECT SUM(t.amount) FROM pos_tenders t JOIN pos_sales s ON s.tenant_id=t.tenant_id AND s.id=t.sale_id              WHERE t.tenant_id=$1 AND s.session_id=$2 AND t.status='ACCEPTED' AND t.tender_type='CASH'),0)            + COALESCE((SELECT SUM(CASE WHEN movement_type='CASH_IN' THEN amount ELSE -amount END)              FROM pos_cash_movements WHERE tenant_id=$1 AND session_id=$2),0)          )::text AS expected_cash",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .bind(session.get::<String, _>("opening_float"))
    .fetch_one(&mut *tx)
    .await;
    let Ok(totals) = totals else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "cash reconciliation query failed");
    };
    let expected_cash: String = totals.get("expected_cash");
    let variance = sqlx::query_scalar::<_, String>(
        "SELECT ($1::numeric - $2::numeric)::text",
    )
    .bind(&input.closing_cash)
    .bind(&expected_cash)
    .fetch_one(&mut *tx)
    .await;
    let Ok(variance) = variance else {
        return error(StatusCode::BAD_REQUEST, "cash variance calculation failed");
    };

    let updated = sqlx::query(
        "UPDATE pos_sessions SET status='CLOSED', closed_by=$3, closed_at=now(),          closing_cash=$4::numeric, expected_cash=$5::numeric, cash_variance=$6::numeric, close_note=$7          WHERE tenant_id=$1 AND id=$2 AND status='OPEN'",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .bind(actor.user_id)
    .bind(&input.closing_cash)
    .bind(&expected_cash)
    .bind(&variance)
    .bind(input.note.as_deref().unwrap_or(""))
    .execute(&mut *tx)
    .await;
    if !matches!(updated, Ok(ref result) if result.rows_affected() == 1) {
        return error(StatusCode::CONFLICT, "POS session could not be closed");
    }

    let body = json!({
        "session_id": session_id,
        "status": "CLOSED",
        "opening_float": session.get::<String, _>("opening_float"),
        "expected_cash": expected_cash,
        "closing_cash": input.closing_cash,
        "cash_variance": variance,
    });
    if domain::audit(
        &mut tx,
        actor.tenant_id,
        actor.user_id,
        "pos_session.closed",
        "pos_session",
        session_id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idempotency_id, 200, body.clone())
            .await
            .is_err()
    {
        return error(StatusCode::SERVICE_UNAVAILABLE, "audit/idempotency write failed");
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_count_parser_rejects_negative_and_excess_precision() {
        assert!(valid_amount("1000"));
        assert!(valid_amount("1000.2500"));
        assert!(!valid_amount("-1"));
        assert!(!valid_amount("1.00000"));
        assert!(!valid_amount("1."));
    }
}

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Deserialize)]
struct CloseSessionInput {
    closing_cash: String,
    note: Option<String>,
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
        && fraction
            .is_none_or(|v| !v.is_empty() && v.len() <= 4 && v.bytes().all(|b| b.is_ascii_digit()))
}

fn positive_amount(value: &str) -> bool {
    valid_amount(value) && value.bytes().any(|b| b.is_ascii_digit() && b != b'0')
}

fn manual_acceptance_allowed(tender_type: &str) -> bool {
    tender_type == "CASH"
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/pos/sessions/{session_id}/close", post(close_session))
        .route("/pos/tenders/{tender_id}/accept", post(accept_tender))
        .route(
            "/pos/sessions/{session_id}/cash-movements",
            post(create_cash_movement),
        )
        .route(
            "/pos/sessions/{session_id}/approve_variance",
            post(approve_variance),
        )
}

async fn close_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<Uuid>,
    Json(input): Json<CloseSessionInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "pos.sessions.close").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    if !valid_amount(&input.closing_cash) || input.note.as_ref().is_some_and(|v| v.len() > 500) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "closing_cash must be a non-negative decimal and note must be at most 500 characters",
        );
    }

    let request = json!({
        "session_id": session_id,
        "closing_cash": input.closing_cash,
        "note": input.note,
    });
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let actor = match domain::authorize_principal(&principal, "pos.sessions.close") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, actor.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
        return domain::error_response(StatusCode::NOT_FOUND, "POS session not found");
    };
    if session.get::<String, _>("status") != "OPEN" {
        return domain::error_response(StatusCode::CONFLICT, "POS session is not open");
    }

    let unfinished = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM pos_sales WHERE tenant_id=$1 AND session_id=$2 AND status='DRAFT')          OR EXISTS (SELECT 1 FROM pos_tenders t JOIN pos_sales s ON s.tenant_id=t.tenant_id AND s.id=t.sale_id          WHERE t.tenant_id=$1 AND s.session_id=$2 AND t.status='PENDING')",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(unfinished, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "session has draft sales or pending tenders",
        );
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "cash reconciliation query failed",
        );
    };
    let expected_cash: String = totals.get("expected_cash");
    let variance = sqlx::query_scalar::<_, String>("SELECT ($1::numeric - $2::numeric)::text")
        .bind(&input.closing_cash)
        .bind(&expected_cash)
        .fetch_one(&mut *tx)
        .await;
    let Ok(variance) = variance else {
        return domain::error_response(StatusCode::BAD_REQUEST, "cash variance calculation failed");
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
        return domain::error_response(StatusCode::CONFLICT, "POS session could not be closed");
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

async fn approve_variance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "pos.sessions.variance_approve").await
    {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    let request = json!({"session_id": session_id, "action": "approve_variance"});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let actor = match domain::authorize_principal(&principal, "pos.sessions.variance_approve") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, actor.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idempotency_id) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };

    let session = sqlx::query(
        "SELECT status, variance_approved FROM pos_sessions WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await;
    let session = match session {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "POS session not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if session.get::<String, _>("status") != "CLOSED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only closed sessions can have their variance approved",
        );
    }
    if session.get::<bool, _>("variance_approved") {
        return domain::error_response(StatusCode::CONFLICT, "variance has already been approved");
    }

    let updated = sqlx::query(
        "UPDATE pos_sessions SET variance_approved=true WHERE tenant_id=$1 AND id=$2 RETURNING id, expected_cash::text, closing_cash::text, cash_variance::text",
    )
    .bind(actor.tenant_id)
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match updated {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::CONFLICT, "session could not be updated");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };

    let body = json!({
        "session_id": session_id,
        "status": "CLOSED",
        "variance_approved": true,
        "expected_cash": row.get::<String, _>("expected_cash"),
        "closing_cash": row.get::<String, _>("closing_cash"),
        "cash_variance": row.get::<String, _>("cash_variance"),
    });
    if domain::audit(
        &mut tx,
        actor.tenant_id,
        actor.user_id,
        "pos_session.variance_approved",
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

async fn accept_tender(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(tender_id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "pos.tenders.accept").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    let request = json!({"tender_id": tender_id, "action": "accept"});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let actor = match domain::authorize_principal(&principal, "pos.tenders.accept") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, actor.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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

    let row = sqlx::query(
        "SELECT t.status AS tender_status, t.tender_type, t.amount::text AS tender_amount, t.sale_id,          s.status AS sale_status, s.session_id, s.total_amount::text AS total_amount,          ps.status AS session_status, r.warehouse_id          FROM pos_tenders t          JOIN pos_sales s ON s.tenant_id=t.tenant_id AND s.id=t.sale_id          JOIN pos_sessions ps ON ps.tenant_id=s.tenant_id AND ps.id=s.session_id          JOIN pos_registers r ON r.tenant_id=ps.tenant_id AND r.id=ps.register_id          WHERE t.tenant_id=$1 AND t.id=$2 FOR UPDATE OF t,s,ps",
    )
    .bind(actor.tenant_id)
    .bind(tender_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(row)) = row else {
        return domain::error_response(StatusCode::NOT_FOUND, "POS tender not found");
    };
    if !manual_acceptance_allowed(&row.get::<String, _>("tender_type")) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "non-cash tenders require a verified provider settlement event",
        );
    }
    if row.get::<String, _>("tender_status") != "PENDING"
        || row.get::<String, _>("sale_status") != "DRAFT"
        || row.get::<String, _>("session_status") != "OPEN"
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "tender, sale or session is not in an accept-ready state",
        );
    }

    let sale_id: Uuid = row.get("sale_id");
    let accepted = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(SUM(amount),0)::text FROM pos_tenders          WHERE tenant_id=$1 AND sale_id=$2 AND status='ACCEPTED'",
    )
    .bind(actor.tenant_id)
    .bind(sale_id)
    .fetch_one(&mut *tx)
    .await;
    let Ok(accepted) = accepted else {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "accepted tender total unavailable",
        );
    };
    let new_total =
        sqlx::query_scalar::<_, bool>("SELECT ($1::numeric + $2::numeric) <= $3::numeric")
            .bind(&accepted)
            .bind(row.get::<String, _>("tender_amount"))
            .bind(row.get::<String, _>("total_amount"))
            .fetch_one(&mut *tx)
            .await;
    if !matches!(new_total, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "accepted tenders cannot exceed the sale total",
        );
    }
    if sqlx::query("UPDATE pos_tenders SET status='ACCEPTED' WHERE tenant_id=$1 AND id=$2 AND status='PENDING'")
        .bind(actor.tenant_id).bind(tender_id).execute(&mut *tx).await
        .is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "tender acceptance failed");
    }

    let fully_paid =
        sqlx::query_scalar::<_, bool>("SELECT ($1::numeric + $2::numeric) = $3::numeric")
            .bind(&accepted)
            .bind(row.get::<String, _>("tender_amount"))
            .bind(row.get::<String, _>("total_amount"))
            .fetch_one(&mut *tx)
            .await;
    let mut completed = false;
    if matches!(fully_paid, Ok(true)) {
        let lines = sqlx::query(
            "SELECT item_id, SUM(quantity)::text AS quantity FROM pos_sale_lines              WHERE tenant_id=$1 AND sale_id=$2 GROUP BY item_id ORDER BY item_id",
        )
        .bind(actor.tenant_id)
        .bind(sale_id)
        .fetch_all(&mut *tx)
        .await;
        let Ok(lines) = lines else {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "POS sale lines unavailable",
            );
        };
        if lines.is_empty() {
            return domain::error_response(StatusCode::CONFLICT, "sale has no inventory lines");
        }
        let warehouse_id: Uuid = row.get("warehouse_id");
        for line in &lines {
            if sqlx::query(
                "INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by)                  VALUES($1,$2,$3,$4,'ISSUE','OUT',$5::numeric,'POS_SALE',$6,$7)",
            )
            .bind(Uuid::new_v4())
            .bind(actor.tenant_id)
            .bind(warehouse_id)
            .bind(line.get::<Uuid, _>("item_id"))
            .bind(line.get::<String, _>("quantity"))
            .bind(sale_id.to_string())
            .bind(actor.user_id)
            .execute(&mut *tx)
            .await
            .is_err()
            {
                return domain::error_response(StatusCode::CONFLICT, "insufficient stock or POS stock issue rejected");
            }
        }
        if sqlx::query("UPDATE pos_sales SET status='COMPLETED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'")
            .bind(actor.tenant_id).bind(sale_id).execute(&mut *tx).await
            .is_err()
        {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "POS sale completion failed");
        }
        completed = true;
    }

    let body = json!({
        "tender_id": tender_id,
        "sale_id": sale_id,
        "tender_status": "ACCEPTED",
        "sale_status": if completed { "COMPLETED" } else { "DRAFT" },
        "stock_consumed": completed,
    });
    if domain::audit(
        &mut tx,
        actor.tenant_id,
        actor.user_id,
        "pos_tender.accepted",
        "pos_tender",
        tender_id,
        body.clone(),
    )
    .await
    .is_err()
        || (completed
            && domain::audit(
                &mut tx,
                actor.tenant_id,
                actor.user_id,
                "pos_sale.completed",
                "pos_sale",
                sale_id,
                body.clone(),
            )
            .await
            .is_err())
        || domain::complete_idempotency(&mut tx, idempotency_id, 200, body.clone())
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
    (StatusCode::OK, Json(body)).into_response()
}

#[derive(Deserialize)]
struct CashMovementInput {
    movement_type: String,
    amount: String,
    note: Option<String>,
}

async fn create_cash_movement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<Uuid>,
    Json(input): Json<CashMovementInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "pos.cash_movements.create").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    if !matches!(
        input.movement_type.as_str(),
        "CASH_IN" | "CASH_OUT" | "REFUND"
    ) || !positive_amount(&input.amount)
        || input.note.as_ref().is_some_and(|v| v.len() > 255)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "movement_type, positive amount or note is invalid",
        );
    }
    let request = json!({
        "session_id": session_id,
        "movement_type": input.movement_type,
        "amount": input.amount,
        "note": input.note,
    });
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let actor = match domain::authorize_principal(&principal, "pos.cash_movements.create") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, actor.tenant_id, key, &request).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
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
    let session =
        sqlx::query("SELECT status FROM pos_sessions WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(actor.tenant_id)
            .bind(session_id)
            .fetch_optional(&mut *tx)
            .await;
    let Ok(Some(session)) = session else {
        return domain::error_response(StatusCode::NOT_FOUND, "POS session not found");
    };
    if session.get::<String, _>("status") != "OPEN" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "cash movements require an open POS session",
        );
    }
    let id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO pos_cash_movements(id,tenant_id,session_id,movement_type,amount,note,created_by) VALUES($1,$2,$3,$4,$5::numeric,$6,$7)",
    )
    .bind(id)
    .bind(actor.tenant_id)
    .bind(session_id)
    .bind(&input.movement_type)
    .bind(&input.amount)
    .bind(input.note.as_deref().unwrap_or(""))
    .bind(actor.user_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "cash movement rejected");
    }
    let body = json!({
        "id": id,
        "session_id": session_id,
        "movement_type": input.movement_type,
        "amount": input.amount,
        "status": "RECORDED",
    });
    if domain::audit(
        &mut tx,
        actor.tenant_id,
        actor.user_id,
        "pos_cash_movement.created",
        "pos_cash_movement",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idempotency_id, 201, body.clone())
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    #[test]
    fn manual_tender_acceptance_requires_verified_non_cash_settlement() {
        assert!(manual_acceptance_allowed("CASH"));
        assert!(!manual_acceptance_allowed("CARD"));
        assert!(!manual_acceptance_allowed("BANK_TRANSFER"));
        assert!(!manual_acceptance_allowed("MOBILE_PAYMENT"));
        assert!(!manual_acceptance_allowed("OTHER"));
    }

    #[test]
    fn cash_count_parser_rejects_negative_and_excess_precision() {
        assert!(valid_amount("1000"));
        assert!(valid_amount("1000.2500"));
        assert!(!valid_amount("-1"));
        assert!(!valid_amount("1.00000"));
        assert!(!valid_amount("1."));
        assert!(positive_amount("0.0001"));
        assert!(!positive_amount("0.0000"));
    }

    #[tokio::test]
    async fn session_close_reconciles_cash_and_blocks_unfinished_tenders() {
        use axum::{body::Body, http::Request};
        use std::env;
        use tower::ServiceExt;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let admin_url =
            env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
        let runtime_url = env::var("RUST_DATABASE_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .expect("non-owner runtime database URL is required");
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect(&admin_url)
            .await
            .expect("connect as isolated fixture administrator");
        let runtime = PgPoolOptions::new()
            .max_connections(4)
            .connect(&runtime_url)
            .await
            .expect("connect as non-owner runtime role");

        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();
        let role = Uuid::new_v4();
        let branch = Uuid::new_v4();
        let warehouse = Uuid::new_v4();
        let register = Uuid::new_v4();
        let session = Uuid::new_v4();
        let sale = Uuid::new_v4();
        let subject = format!("pos-close-subject-{user}");
        let (token, issuer, server) = crate::auth::signed_test_oidc_token(tenant, &subject).await;

        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS close test',$2)")
            .bind(tenant)
            .bind(format!("pos-close-{tenant}"))
            .execute(&admin)
            .await
            .expect("create isolated tenant");
        sqlx::query("INSERT INTO users(id,tenant_id,email,password_hash,display_name) VALUES($1,$2,$3,'test-only','POS close test')")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .execute(&admin)
            .await
            .expect("create tenant user");
        sqlx::query("INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,$4,$5)")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(user)
            .bind(&issuer)
            .bind(&subject)
            .execute(&admin)
            .await
            .expect("link OIDC subject");
        sqlx::query("INSERT INTO roles(id,tenant_id,name) VALUES($1,$2,'POS closer')")
            .bind(role)
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("create POS role");
        sqlx::query("INSERT INTO user_roles(tenant_id,user_id,role_id) VALUES($1,$2,$3)")
            .bind(tenant)
            .bind(user)
            .bind(role)
            .execute(&admin)
            .await
            .expect("assign POS role");
        let permission = sqlx::query(
            "INSERT INTO role_permissions(tenant_id,role_id,permission_id)
             SELECT $2,$1,id FROM permissions WHERE code='pos.sessions.close'
             ON CONFLICT DO NOTHING",
        )
        .bind(role)
        .bind(tenant)
        .execute(&admin)
        .await
        .expect("grant session close permission");
        assert_eq!(permission.rows_affected(), 1, "close permission must exist");

        sqlx::query(
            "INSERT INTO branches(id,tenant_id,code,name) VALUES($1,$2,$3,'POS close branch')",
        )
        .bind(branch)
        .bind(tenant)
        .bind(format!("PC-{branch}"))
        .execute(&admin)
        .await
        .expect("create branch");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'POS close warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(format!("PC-{warehouse}"))
        .execute(&admin)
        .await
        .expect("create warehouse");
        sqlx::query(
            "INSERT INTO branch_warehouses(id,tenant_id,branch_id,warehouse_id) VALUES($1,$2,$3,$4)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(branch)
        .bind(warehouse)
        .execute(&admin)
        .await
        .expect("assign warehouse to branch");
        sqlx::query("INSERT INTO pos_registers(id,tenant_id,branch_id,warehouse_id,code,name) VALUES($1,$2,$3,$4,$5,'POS close register')")
            .bind(register)
            .bind(tenant)
            .bind(branch)
            .bind(warehouse)
            .bind(format!("PC-{register}"))
            .execute(&admin)
            .await
            .expect("create POS register");
        sqlx::query("INSERT INTO pos_sessions(id,tenant_id,register_id,opened_by,opening_float) VALUES($1,$2,$3,$4,100)")
            .bind(session)
            .bind(tenant)
            .bind(register)
            .bind(user)
            .execute(&admin)
            .await
            .expect("create open POS session");
        sqlx::query("INSERT INTO pos_sales(id,tenant_id,session_id,sale_number,currency,subtotal,discount_amount,tax_amount,total_amount,status,created_by) VALUES($1,$2,$3,$4,'MMK',30,0,0,30,'COMPLETED',$5)")
            .bind(sale)
            .bind(tenant)
            .bind(session)
            .bind(format!("PC-{sale}"))
            .bind(user)
            .execute(&admin)
            .await
            .expect("create completed cash sale");
        sqlx::query("INSERT INTO pos_tenders(id,tenant_id,sale_id,tender_type,amount,status) VALUES($1,$2,$3,'CASH',30,'ACCEPTED')")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(sale)
            .execute(&admin)
            .await
            .expect("create accepted cash tender");
        for (movement_type, amount) in [("CASH_IN", "20"), ("CASH_OUT", "5"), ("REFUND", "2")] {
            sqlx::query("INSERT INTO pos_cash_movements(id,tenant_id,session_id,movement_type,amount,created_by) VALUES($1,$2,$3,$4,$5::numeric,$6)")
                .bind(Uuid::new_v4())
                .bind(tenant)
                .bind(session)
                .bind(movement_type)
                .bind(amount)
                .bind(user)
                .execute(&admin)
                .await
                .expect("create cash drawer movement");
        }

        let app = routes().with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let authorization = format!("Bearer {token}");
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/pos/sessions/{session}/close"))
                    .header("content-type", "application/json")
                    .header("authorization", &authorization)
                    .header("idempotency-key", "pos-close-reconcile-001")
                    .body(Body::from(r#"{"closing_cash":"143"}"#))
                    .expect("build POS close request"),
            )
            .await
            .expect("dispatch POS close request");
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "opening float 100 + cash tender 30 + cash-in 20 - cash-out 5 - refund 2 must reconcile to 143"
        );
        let reconciled = sqlx::query(
            "SELECT status, expected_cash::text AS expected_cash,
                    closing_cash::text AS closing_cash, cash_variance::text AS cash_variance
             FROM pos_sessions WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(session)
        .fetch_one(&admin)
        .await
        .expect("read closed session reconciliation");
        assert_eq!(reconciled.get::<String, _>("status"), "CLOSED");
        assert_eq!(reconciled.get::<String, _>("expected_cash"), "143.0000");
        assert_eq!(reconciled.get::<String, _>("closing_cash"), "143.0000");
        assert_eq!(reconciled.get::<String, _>("cash_variance"), "0.0000");

        let replay = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/pos/sessions/{session}/close"))
                    .header("content-type", "application/json")
                    .header("authorization", &authorization)
                    .header("idempotency-key", "pos-close-reconcile-001")
                    .body(Body::from(r#"{"closing_cash":"143"}"#))
                    .expect("build replayed POS close request"),
            )
            .await
            .expect("dispatch replayed POS close request");
        assert_eq!(
            replay.status(),
            StatusCode::OK,
            "same-key close must replay"
        );

        let blocked_session = Uuid::new_v4();
        let blocked_sale = Uuid::new_v4();
        sqlx::query("INSERT INTO pos_sessions(id,tenant_id,register_id,opened_by,opening_float) VALUES($1,$2,$3,$4,0)")
            .bind(blocked_session)
            .bind(tenant)
            .bind(register)
            .bind(user)
            .execute(&admin)
            .await
            .expect("open second session after first close");
        sqlx::query("INSERT INTO pos_sales(id,tenant_id,session_id,sale_number,currency,subtotal,discount_amount,tax_amount,total_amount,status,created_by) VALUES($1,$2,$3,$4,'MMK',10,0,0,10,'DRAFT',$5)")
            .bind(blocked_sale)
            .bind(tenant)
            .bind(blocked_session)
            .bind(format!("PC-D-{blocked_sale}"))
            .bind(user)
            .execute(&admin)
            .await
            .expect("create unfinished draft sale");
        sqlx::query("INSERT INTO pos_tenders(id,tenant_id,sale_id,tender_type,amount,status) VALUES($1,$2,$3,'CASH',10,'PENDING')")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(blocked_sale)
            .execute(&admin)
            .await
            .expect("create pending tender");
        let blocked = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/pos/sessions/{blocked_session}/close"))
                    .header("content-type", "application/json")
                    .header("authorization", &authorization)
                    .header("idempotency-key", "pos-close-unfinished-001")
                    .body(Body::from(r#"{"closing_cash":"0"}"#))
                    .expect("build blocked POS close request"),
            )
            .await
            .expect("dispatch blocked POS close request");
        assert_eq!(
            blocked.status(),
            StatusCode::CONFLICT,
            "session close must fail closed while a draft sale or pending tender exists"
        );
        let remains_open = sqlx::query_scalar::<_, bool>(
            "SELECT status='OPEN' AND closed_at IS NULL AND closing_cash IS NULL
             FROM pos_sessions WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(blocked_session)
        .fetch_one(&admin)
        .await
        .expect("verify blocked session remains open");
        assert!(remains_open, "blocked close must not mutate session state");

        server.await.expect("complete local JWKS response");
        unsafe {
            env::remove_var("ARIMA_TEST_ALLOW_HTTP");
            env::remove_var("ARIMA_OIDC_ISSUER");
            env::remove_var("ARIMA_OIDC_AUDIENCE");
            env::remove_var("ARIMA_OIDC_TENANT_CLAIM");
            env::remove_var("ARIMA_OIDC_JWKS_URL");
        }
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn pos_routes_isolate_other_tenant_sessions_and_registers() {
        use crate::test_support::{connect_pools, seed_identity, send_json};
        use axum::{Router, http::Method};

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "pos-tenant-isolation",
            &[
                "pos.sessions.read",
                "pos.sessions.close",
                "pos.registers.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        let tenant_b = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        let branch_b = Uuid::new_v4();
        let warehouse_b = Uuid::new_v4();
        let register_b = Uuid::new_v4();
        let session_b = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'POS tenant B',$2)")
            .bind(tenant_b)
            .bind(format!("pos-isolation-b-{tenant_b}"))
            .execute(&admin)
            .await
            .expect("seed isolated tenant B");
        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','POS tenant B user')",
        )
        .bind(user_b)
        .bind(tenant_b)
        .bind(format!("{user_b}@example.test"))
        .execute(&admin)
        .await
        .expect("seed tenant B user");
        sqlx::query(
            "INSERT INTO branches(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B branch')",
        )
        .bind(branch_b)
        .bind(tenant_b)
        .bind(branch_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B branch");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B warehouse')",
        )
        .bind(warehouse_b)
        .bind(tenant_b)
        .bind(warehouse_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B warehouse");
        sqlx::query(
            "INSERT INTO pos_registers(id,tenant_id,branch_id,warehouse_id,code,name)
             VALUES($1,$2,$3,$4,$5,'Tenant B register')",
        )
        .bind(register_b)
        .bind(tenant_b)
        .bind(branch_b)
        .bind(warehouse_b)
        .bind(register_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B register");
        sqlx::query(
            "INSERT INTO pos_sessions(id,tenant_id,register_id,opened_by,opening_float)
             VALUES($1,$2,$3,$4,25)",
        )
        .bind(session_b)
        .bind(tenant_b)
        .bind(register_b)
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B open session");

        let app = Router::new()
            .merge(crate::pos::routes())
            .merge(routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        let (sessions_status, sessions) =
            send_json(&app, Method::GET, "/pos/sessions", &token, None, None).await;
        assert_eq!(sessions_status, StatusCode::OK);
        assert_eq!(sessions, json!([]));
        let (registers_status, registers) =
            send_json(&app, Method::GET, "/pos/registers", &token, None, None).await;
        assert_eq!(registers_status, StatusCode::OK);
        assert_eq!(registers, json!([]));

        let (close_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/pos/sessions/{session_b}/close"),
            &token,
            Some("pos-isolation-close-001"),
            Some(json!({"closing_cash": "25"})),
        )
        .await;
        assert_eq!(close_status, StatusCode::NOT_FOUND);
        let session_state: String =
            sqlx::query_scalar("SELECT status FROM pos_sessions WHERE tenant_id=$1 AND id=$2")
                .bind(tenant_b)
                .bind(session_b)
                .fetch_one(&admin)
                .await
                .expect("read tenant B session state");
        assert_eq!(session_state, "OPEN");
        let tenant_side_effects: (i64, i64) = sqlx::query_as(
            "SELECT
                (SELECT count(*) FROM idempotency_keys WHERE tenant_id=$1),
                (SELECT count(*) FROM audit_events WHERE tenant_id=$1)",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count tenant A side effects");
        assert_eq!(tenant_side_effects, (0, 0));

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

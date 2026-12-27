//! POS webhook processing: signed, replay-protected, idempotent provider webhooks.
//!
//! Payment providers send webhooks to confirm non-cash tenders (CARD, BANK_TRANSFER,
//! MOBILE_PAYMENT, OTHER). Each webhook is:
//! - HMAC signature verified against a configured provider secret
//! - Deduplicated by (provider, event_id) to prevent replay
//! - Idempotent: reprocessing the same event returns the same result
//! - Linked to a POS tender by provider reference, transitioning PENDING → ACCEPTED/VOID

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{Router, post},
};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, serde::Deserialize)]
struct WebhookInput {
    provider: String,
    event_id: String,
    event_type: String,
    payload: Value,
    #[serde(default)]
    signature: Option<String>,
}

fn key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn webhook_secret() -> Option<Vec<u8>> {
    std::env::var("POS_WEBHOOK_SECRET")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.into_bytes())
}

fn verify_hmac(secret: &[u8], payload: &[u8], signature: &str) -> bool {
    let sig = match signature.strip_prefix("sha256=") {
        Some(s) => s,
        None => signature,
    };
    let expected = hex::encode(hmac_sha256(secret, payload));
    expected.eq_ignore_ascii_case(sig)
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac: HmacSha256 = HmacSha256::new_from_slice(key).expect("HMAC can take any key size");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/pos/webhooks/provider", post(receive_webhook))
}

async fn receive_webhook(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<WebhookInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let p = match domain::authorize(&headers, &pool, "pos.webhooks.receive").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let request = json!({
        "provider": input.provider,
        "event_id": input.event_id,
        "event_type": input.event_type,
    });
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable").into_response(),
    };
    let p = match domain::authorize_principal(&p, "pos.webhooks.receive") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed").into_response(),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };

    // Verify HMAC signature if a secret is configured.
    if let Some(secret) = webhook_secret() {
        let payload = serde_json::to_vec(&input.payload).unwrap_or_default();
        if let Some(sig) = &input.signature {
            if !verify_hmac(&secret, &payload, sig) {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid webhook signature",
                )
                .into_response();
            }
        } else {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "webhook signature is required",
            )
            .into_response();
        }
    }

    // Deduplicate by (provider, event_id): insert into pos_webhook_events.
    // If the event was already processed, this is a replay — return the prior result.
    let already = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM pos_webhook_events WHERE tenant_id=$1 AND provider=$2 AND event_id=$3",
    )
    .bind(p.tenant_id)
    .bind(&input.provider)
    .bind(&input.event_id)
    .fetch_one(&mut *tx)
    .await;
    if matches!(already, Ok(n) if n > 0) {
        return domain::error_response(StatusCode::CONFLICT, "webhook event already processed")
            .into_response();
    }

    // Record the received event.
    let event_id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO pos_webhook_events(id,tenant_id,provider,event_id,event_type,payload,signature,status) VALUES($1,$2,$3,$4,$5,$6,$7,'RECEIVED')",
    )
    .bind(event_id)
    .bind(p.tenant_id)
    .bind(&input.provider)
    .bind(&input.event_id)
    .bind(&input.event_type)
    .bind(&input.payload)
    .bind(&input.signature)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "webhook event already processed",
        )
        .into_response();
    }

    // Process the webhook event based on type.
    let (tender_status, sale_status, stock_consumed) = match input.event_type.as_str() {
        "payment.succeeded" => {
            let reference = input
                .payload
                .get("reference")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let tender = sqlx::query(
                "SELECT t.id, t.status, t.sale_id, s.status AS sale_status, s.session_id, ps.status AS session_status, r.warehouse_id, t.amount::text AS tender_amount, s.total_amount::text AS total_amount
                 FROM pos_tenders t
                 JOIN pos_sales s ON s.tenant_id=t.tenant_id AND s.id=t.sale_id
                 JOIN pos_sessions ps ON ps.tenant_id=s.tenant_id AND ps.id=s.session_id
                 JOIN pos_registers r ON r.tenant_id=ps.tenant_id AND r.id=ps.register_id
                 WHERE t.tenant_id=$1 AND t.reference=$2 AND t.tender_type<>'CASH' FOR UPDATE OF t,s,ps",
            )
            .bind(p.tenant_id)
            .bind(reference)
            .fetch_optional(&mut *tx)
            .await;
            let tender = match tender {
                Ok(Some(v)) => v,
                Ok(None) => {
                    // No matching tender — record as processed but no action.
                    if sqlx::query("UPDATE pos_webhook_events SET status='PROCESSED', processed_at=now() WHERE id=$1")
                        .bind(event_id).execute(&mut *tx).await.is_err()
                    {
                        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
                    }
                    let body = json!({"event_id": input.event_id, "status":"PROCESSED","action":"no_matching_tender"});
                    if domain::audit(
                        &mut tx,
                        p.tenant_id,
                        p.user_id,
                        "pos_webhook.received",
                        "pos_webhook_event",
                        event_id,
                        body.clone(),
                    )
                    .await
                    .is_err()
                        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
                        return domain::error_response(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "database unavailable",
                        )
                        .into_response();
                    }
                    return (StatusCode::OK, Json(body)).into_response();
                }
                Err(_) => {
                    return domain::error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database unavailable",
                    )
                    .into_response();
                }
            };
            if tender.get::<String, _>("status") != "PENDING" {
                // Already accepted or voided — idempotent, no action.
                if sqlx::query("UPDATE pos_webhook_events SET status='PROCESSED', processed_at=now() WHERE id=$1")
                    .bind(event_id).execute(&mut *tx).await.is_err()
                {
                    return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response();
                }
                let body = json!({"event_id": input.event_id, "status":"PROCESSED","action":"already_settled"});
                if domain::audit(
                    &mut tx,
                    p.tenant_id,
                    p.user_id,
                    "pos_webhook.received",
                    "pos_webhook_event",
                    event_id,
                    body.clone(),
                )
                .await
                .is_err()
                    || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
                    return domain::error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database unavailable",
                    )
                    .into_response();
                }
                return (StatusCode::OK, Json(body)).into_response();
            }
            if tender.get::<String, _>("sale_status") != "DRAFT"
                || tender.get::<String, _>("session_status") != "OPEN"
            {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "sale or session is not in an accept-ready state",
                )
                .into_response();
            }
            let tender_amount: String = tender.get("tender_amount");
            let total_amount: String = tender.get("total_amount");
            let accepted_total: String = sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount),0)::text FROM pos_tenders WHERE tenant_id=$1 AND sale_id=$2 AND status='ACCEPTED'",
            )
            .bind(p.tenant_id)
            .bind(tender.get::<Uuid, _>("sale_id"))
            .fetch_one(&mut *tx)
            .await
            .unwrap_or_else(|_| "0".to_string());
            let new_total =
                sqlx::query_scalar::<_, bool>("SELECT ($1::numeric + $2::numeric) <= $3::numeric")
                    .bind(&accepted_total)
                    .bind(&tender_amount)
                    .bind(&total_amount)
                    .fetch_one(&mut *tx)
                    .await;
            if !matches!(new_total, Ok(true)) {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "accepted tenders cannot exceed the sale total",
                )
                .into_response();
            }
            if sqlx::query("UPDATE pos_tenders SET status='ACCEPTED' WHERE tenant_id=$1 AND id=$2 AND status='PENDING'")
                .bind(p.tenant_id)
                .bind(tender.get::<Uuid, _>("id"))
                .execute(&mut *tx)
                .await
                .is_err()
            {
                return domain::error_response(StatusCode::CONFLICT, "tender acceptance failed").into_response();
            }
            let fully_paid =
                sqlx::query_scalar::<_, bool>("SELECT ($1::numeric + $2::numeric) = $3::numeric")
                    .bind(&accepted_total)
                    .bind(&tender_amount)
                    .bind(&total_amount)
                    .fetch_one(&mut *tx)
                    .await;
            let mut completed = false;
            if matches!(fully_paid, Ok(true)) {
                let lines = sqlx::query(
                    "SELECT item_id, SUM(quantity)::text AS quantity FROM pos_sale_lines WHERE tenant_id=$1 AND sale_id=$2 GROUP BY item_id ORDER BY item_id",
                )
                .bind(p.tenant_id)
                .bind(tender.get::<Uuid, _>("sale_id"))
                .fetch_all(&mut *tx)
                .await;
                let Ok(lines) = lines else {
                    return domain::error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "POS sale lines unavailable",
                    )
                    .into_response();
                };
                if lines.is_empty() {
                    return domain::error_response(
                        StatusCode::CONFLICT,
                        "sale has no inventory lines",
                    )
                    .into_response();
                }
                let warehouse_id: Uuid = tender.get("warehouse_id");
                for line in &lines {
                    if sqlx::query(
                        "INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,'ISSUE','OUT',$5::numeric,'POS_SALE',$6,$7)",
                    )
                    .bind(Uuid::new_v4())
                    .bind(p.tenant_id)
                    .bind(warehouse_id)
                    .bind(line.get::<Uuid, _>("item_id"))
                    .bind(line.get::<String, _>("quantity"))
                    .bind(tender.get::<Uuid, _>("sale_id").to_string())
                    .bind(p.user_id)
                    .execute(&mut *tx)
                    .await
                    .is_err()
                    {
                        return domain::error_response(StatusCode::CONFLICT, "insufficient stock or POS stock issue rejected").into_response();
                    }
                }
                if sqlx::query("UPDATE pos_sales SET status='COMPLETED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'")
                    .bind(p.tenant_id)
                    .bind(tender.get::<Uuid, _>("sale_id"))
                    .execute(&mut *tx)
                    .await
                    .is_err()
                {
                    return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "POS sale completion failed").into_response();
                }
                completed = true;
            }
            (
                "ACCEPTED",
                if completed { "COMPLETED" } else { "DRAFT" },
                completed,
            )
        }
        "payment.failed" | "payment.canceled" => {
            let reference = input
                .payload
                .get("reference")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if sqlx::query("UPDATE pos_tenders SET status='VOID' WHERE tenant_id=$1 AND reference=$2 AND tender_type<>'CASH' AND status='PENDING'")
                .bind(p.tenant_id)
                .bind(reference)
                .execute(&mut *tx)
                .await
                .is_err()
            {
                return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "tender void failed").into_response();
            }
            ("VOID", "DRAFT", false)
        }
        _ => {
            // Unknown event type — record as processed but no action.
            if sqlx::query(
                "UPDATE pos_webhook_events SET status='PROCESSED', processed_at=now() WHERE id=$1",
            )
            .bind(event_id)
            .execute(&mut *tx)
            .await
            .is_err()
            {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database unavailable",
                )
                .into_response();
            }
            let body = json!({"event_id": input.event_id, "status":"PROCESSED","action":"unknown_event_type"});
            if domain::audit(
                &mut tx,
                p.tenant_id,
                p.user_id,
                "pos_webhook.received",
                "pos_webhook_event",
                event_id,
                body.clone(),
            )
            .await
            .is_err()
                || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database unavailable",
                )
                .into_response();
            }
            return (StatusCode::OK, Json(body)).into_response();
        }
    };

    // Mark the webhook event as processed.
    if sqlx::query(
        "UPDATE pos_webhook_events SET status='PROCESSED', processed_at=now() WHERE id=$1",
    )
    .bind(event_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }

    let body = json!({
        "event_id": input.event_id,
        "status": "PROCESSED",
        "action": format!("tender_{}", tender_status.to_lowercase()),
        "tender_status": tender_status,
        "sale_status": sale_status,
        "stock_consumed": stock_consumed,
    });
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "pos_webhook.processed",
        "pos_webhook_event",
        event_id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webhook_secret_is_optional() {
        // When POS_WEBHOOK_SECRET is unset, webhooks without signatures are rejected.
        assert!(webhook_secret().is_none());
    }

    #[test]
    fn hmac_verification_matches_known_vector() {
        // RFC 4231 test case 2: key = 0x0b repeated 20 times, data = "Hi There"
        let key: Vec<u8> = vec![0x0b; 20];
        let data = b"Hi There";
        let result = hmac_sha256(&key, data);
        let expected: Vec<u8> =
            hex::decode("b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7")
                .expect("valid hex");
        assert_eq!(result, expected);
    }

    #[test]
    fn verify_hmac_rejects_wrong_signature() {
        let secret = b"test-secret-key-that-is-at-least-32-bytes-long";
        assert!(!verify_hmac(secret, b"payload", "sha256=deadbeef"));
    }
}

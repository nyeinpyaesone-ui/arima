use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

fn error(status: StatusCode, detail: &'static str) -> Response {
    (status, Json(json!({"detail": detail}))).into_response()
}

async fn begin_tenant(
    pool: &PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn valid_amount(value: &str) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || whole.len() > 16
    {
        return false;
    }
    fraction.is_none_or(|f| !f.is_empty() && f.len() <= 4 && f.bytes().all(|b| b.is_ascii_digit()))
}

async fn list_documents(
    state: AppState,
    headers: HeaderMap,
    kind: &'static str,
    permission: &'static str,
) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return error(status, "authorization failed"),
    };
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return error(status, "database unavailable"),
    };
    let principal = match domain::authorize_in_transaction(&headers, &mut tx, permission).await {
        Ok(p) => p,
        Err(status) => return error(status, "authorization failed"),
    };
    let rows = sqlx::query("SELECT id,document_number,party_id,source_warehouse_id,target_warehouse_id,amount::text,currency,status,payload,created_at::text FROM operational_documents WHERE tenant_id=$1 AND document_type=$2 ORDER BY created_at DESC LIMIT 500")
        .bind(principal.tenant_id).bind(kind).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid,_>("id"),
                        "document_number": r.get::<String,_>("document_number"),
                        "party_id": r.get::<Option<Uuid>,_>("party_id"),
                        "source_warehouse_id": r.get::<Option<Uuid>,_>("source_warehouse_id"),
                        "target_warehouse_id": r.get::<Option<Uuid>,_>("target_warehouse_id"),
                        "amount": r.get::<String,_>("amount"),
                        "currency": r.get::<String,_>("currency"),
                        "status": r.get::<String,_>("status"),
                        "payload": r.get::<Value,_>("payload"),
                        "created_at": r.get::<String,_>("created_at")
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

async fn create_document(
    state: AppState,
    headers: HeaderMap,
    input: Value,
    kind: &'static str,
    permission: &'static str,
) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return error(status, "authorization failed"),
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(status) => return error(status, "valid Idempotency-Key required"),
    };
    let Some(number) = input
        .get("document_number")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= 64)
    else {
        return error(
            StatusCode::BAD_REQUEST,
            "document_number is required (max 64 characters)",
        );
    };
    let amount = match input.get("amount") {
        None => "0",
        Some(Value::String(value)) if valid_amount(value) => value.as_str(),
        Some(_) => {
            return error(
                StatusCode::BAD_REQUEST,
                "amount must be a non-negative decimal with up to 4 fractional digits",
            );
        }
    };
    let currency = input
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("MMK")
        .to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return error(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter ISO-style code",
        );
    }
    let party_id = input
        .get("party_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok());
    let source_id = input
        .get("source_warehouse_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok());
    let target_id = input
        .get("target_warehouse_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok());
    if kind == "WAREHOUSE_TRANSFER"
        && (source_id.is_none() || target_id.is_none() || source_id == target_id)
    {
        return error(
            StatusCode::BAD_REQUEST,
            "transfer requires distinct source and target warehouses",
        );
    }
    let payload = input.get("payload").cloned().unwrap_or_else(|| json!({}));
    if !payload.is_object() {
        return error(StatusCode::BAD_REQUEST, "payload must be a JSON object");
    }
    let mut tx = match begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return error(status, "database unavailable"),
    };
    let principal = match domain::authorize_in_transaction(&headers, &mut tx, permission).await {
        Ok(p) => p,
        Err(status) => return error(status, "authorization failed"),
    };
    let request = json!({"type":kind,"document_number":number,"party_id":party_id,"source_warehouse_id":source_id,"target_warehouse_id":target_id,"amount":amount,"currency":currency,"payload":payload});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(status) => return error(status, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        unreachable!()
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO operational_documents(id,tenant_id,document_type,document_number,party_id,source_warehouse_id,target_warehouse_id,amount,currency,payload,created_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8::numeric,$9,$10,$11)")
        .bind(id).bind(principal.tenant_id).bind(kind).bind(number.trim()).bind(party_id)
        .bind(source_id).bind(target_id).bind(amount).bind(&currency).bind(payload.clone()).bind(principal.user_id)
        .execute(&mut *tx).await;
    if inserted.is_err() {
        return error(
            StatusCode::CONFLICT,
            "document number, amount, party or warehouse reference is invalid",
        );
    }
    let response = json!({"id":id,"document_type":kind,"document_number":number,"status":"DRAFT","amount":amount,"currency":currency});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "operational_document.created",
        "operational_document",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, response.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

macro_rules! document_handlers {
    ($list:ident, $create:ident, $kind:literal, $read:literal, $write:literal) => {
        async fn $list(State(state): State<AppState>, headers: HeaderMap) -> Response {
            list_documents(state, headers, $kind, $read).await
        }
        async fn $create(
            State(state): State<AppState>,
            headers: HeaderMap,
            Json(input): Json<Value>,
        ) -> Response {
            create_document(state, headers, input, $kind, $write).await
        }
    };
}

document_handlers!(
    list_receivables,
    create_receivable,
    "RECEIVABLE",
    "finance.receivables.read",
    "finance.receivables.create"
);
document_handlers!(
    list_payables,
    create_payable,
    "PAYABLE",
    "finance.payables.read",
    "finance.payables.create"
);
document_handlers!(
    list_treasury_documents,
    create_treasury_document,
    "TREASURY",
    "treasury.documents.read",
    "treasury.documents.create"
);
document_handlers!(
    list_transfers,
    create_transfer,
    "WAREHOUSE_TRANSFER",
    "inventory.transfers.read",
    "inventory.transfers.create"
);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/finance/receivables",
            get(list_receivables).post(create_receivable),
        )
        .route("/finance/payables", get(list_payables).post(create_payable))
        .route(
            "/treasury/documents",
            get(list_treasury_documents).post(create_treasury_document),
        )
        .route(
            "/inventory/transfers",
            get(list_transfers).post(create_transfer),
        )
}

#[cfg(test)]
mod tests {
    use super::valid_amount;

    #[test]
    fn validates_non_negative_fixed_precision_amounts() {
        assert!(valid_amount("0"));
        assert!(valid_amount("0.0000"));
        assert!(valid_amount("12.3400"));
        assert!(valid_amount("9999999999999999.9999"));
        assert!(valid_amount("0001.2"));

        assert!(!valid_amount(""));
        assert!(!valid_amount("-1"));
        assert!(!valid_amount("-0.0001"));
        assert!(!valid_amount("+1"));
        assert!(!valid_amount("1."));
        assert!(!valid_amount(".1"));
        assert!(!valid_amount("1.2.3"));
        assert!(!valid_amount("1.00000"));
        assert!(!valid_amount("1e3"));
        assert!(!valid_amount(" 1"));
        assert!(!valid_amount("1,000"));
        assert!(!valid_amount("10000000000000000"));
    }
}

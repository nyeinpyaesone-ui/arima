use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

use crate::validation::{currency_or_default, nonnegative_decimal};

async fn list_documents(
    state: AppState,
    headers: HeaderMap,
    kind: &'static str,
    permission: &'static str,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, permission) {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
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
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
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
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let key = match domain::idempotency_key(&headers) {
        Ok(key) => key,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    let Some(number) = input
        .get("document_number")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= 64)
    else {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "document_number is required (max 64 characters)",
        );
    };
    let amount = match input.get("amount") {
        None => "0",
        Some(Value::String(value)) if nonnegative_decimal(value) => value.as_str(),
        Some(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "amount must be a non-negative decimal with up to 4 fractional digits",
            );
        }
    };
    let Some(currency) = currency_or_default(input.get("currency").and_then(Value::as_str)) else {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter ISO-style code",
        );
    };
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
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "transfer requires distinct source and target warehouses",
        );
    }
    let payload = input.get("payload").cloned().unwrap_or_else(|| json!({}));
    if !payload.is_object() {
        return domain::error_response(StatusCode::BAD_REQUEST, "payload must be a JSON object");
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, permission) {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({"type":kind,"document_number":number,"party_id":party_id,"source_warehouse_id":source_id,"target_warehouse_id":target_id,"amount":amount,"currency":currency,"payload":payload});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, key, &request).await {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
    };
    let idem_id = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO operational_documents(id,tenant_id,document_type,document_number,party_id,source_warehouse_id,target_warehouse_id,amount,currency,payload,created_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8::numeric,$9,$10,$11)")
        .bind(id).bind(principal.tenant_id).bind(kind).bind(number.trim()).bind(party_id)
        .bind(source_id).bind(target_id).bind(amount).bind(&currency).bind(payload.clone()).bind(principal.user_id)
        .execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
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
    use crate::validation::nonnegative_decimal;

    #[test]
    fn validates_non_negative_fixed_precision_amounts() {
        assert!(nonnegative_decimal("0"));
        assert!(nonnegative_decimal("0.0000"));
        assert!(nonnegative_decimal("12.3400"));
        assert!(nonnegative_decimal("9999999999999999.9999"));
        assert!(nonnegative_decimal("0001.2"));

        assert!(!nonnegative_decimal(""));
        assert!(!nonnegative_decimal("-1"));
        assert!(!nonnegative_decimal("-0.0001"));
        assert!(!nonnegative_decimal("+1"));
        assert!(!nonnegative_decimal("1."));
        assert!(!nonnegative_decimal(".1"));
        assert!(!nonnegative_decimal("1.2.3"));
        assert!(!nonnegative_decimal("1.00000"));
        assert!(!nonnegative_decimal("1e3"));
        assert!(!nonnegative_decimal(" 1"));
        assert!(!nonnegative_decimal("1,000"));
        assert!(!nonnegative_decimal("10000000000000000"));
    }
}

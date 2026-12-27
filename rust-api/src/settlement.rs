use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Debug, Deserialize)]
struct Allocation {
    invoice_id: Uuid,
    amount: String,
}

#[derive(Debug, Deserialize)]
struct SettlementInput {
    bank_account_id: Uuid,
    control_account_id: Uuid,
    period_id: Uuid,
    allocations: Vec<Allocation>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CustomerReceiptInput {
    customer_id: Uuid,
    receipt_number: String,
    currency: Option<String>,
    amount: String,
    received_on: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct SupplierPaymentInput {
    supplier_id: Uuid,
    payment_number: String,
    currency: Option<String>,
    amount: String,
    paid_on: String,
}

fn key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

fn positive_decimal(value: &str) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }

    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();

    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 16
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.is_some_and(|digits| {
            digits.is_empty()
                || digits.len() > 4
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return false;
    }

    whole.bytes().any(|byte| byte != b'0')
        || fraction.is_some_and(|digits| digits.bytes().any(|byte| byte != b'0'))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/finance/customer-receipts",
            get(list_customer_receipts).post(create_customer_receipt),
        )
        .route(
            "/finance/customer-receipts/{receipt_id}/post",
            post(post_customer_receipt),
        )
        .route(
            "/finance/supplier-payments",
            get(list_supplier_payments).post(create_supplier_payment),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/post",
            post(post_supplier_payment),
        )
}

async fn post_customer_receipt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<SettlementInput>,
) -> Response {
    post_settlement(state, headers, id, input, true).await
}

async fn post_supplier_payment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<SettlementInput>,
) -> Response {
    post_settlement(state, headers, id, input, false).await
}

async fn list_customer_receipts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.customer_receipts.read").await
    {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "finance.customer_receipts.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows = sqlx::query(
        "SELECT id,customer_id,receipt_number,currency,amount::text,status,received_on::text,created_at::text FROM customer_receipts WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id"),
                        "customer_id": r.get::<Uuid, _>("customer_id"),
                        "receipt_number": r.get::<String, _>("receipt_number"),
                        "currency": r.get::<String, _>("currency"),
                        "amount": r.get::<String, _>("amount"),
                        "status": r.get::<String, _>("status"),
                        "received_on": r.get::<String, _>("received_on"),
                        "created_at": r.get::<String, _>("created_at"),
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

async fn create_customer_receipt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CustomerReceiptInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.customer_receipts.create").await {
            Ok(v) => v,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.receipt_number.trim().is_empty()
        || input.receipt_number.len() > 48
        || input.amount.is_empty()
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "receipt number and amount are required",
        );
    }
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    }
    if !positive_decimal(&input.amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "amount must be a positive decimal",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "finance.customer_receipts.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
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
    let customer = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM customers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.customer_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(customer, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active customer not found in this tenant",
        );
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO customer_receipts(id,tenant_id,customer_id,receipt_number,currency,amount,received_on,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7,$8)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(input.customer_id)
    .bind(input.receipt_number.trim())
    .bind(&currency)
    .bind(&input.amount)
    .bind(input.received_on.as_str())
    .bind(p.user_id)
    .execute(&mut *tx)
    .await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "receipt number or header violates tenant constraints",
        );
    }
    let body = json!({
        "id": id,
        "receipt_number": input.receipt_number.trim(),
        "customer_id": input.customer_id,
        "currency": currency,
        "amount": input.amount,
        "status": "DRAFT",
    });
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "customer_receipt.created",
        "customer_receipt",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

async fn list_supplier_payments(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.supplier_payments.read").await
    {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "finance.supplier_payments.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows = sqlx::query(
        "SELECT id,supplier_id,payment_number,currency,amount::text,status,paid_on::text,created_at::text FROM supplier_payments WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id"),
                        "supplier_id": r.get::<Uuid, _>("supplier_id"),
                        "payment_number": r.get::<String, _>("payment_number"),
                        "currency": r.get::<String, _>("currency"),
                        "amount": r.get::<String, _>("amount"),
                        "status": r.get::<String, _>("status"),
                        "paid_on": r.get::<String, _>("paid_on"),
                        "created_at": r.get::<String, _>("created_at"),
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

async fn create_supplier_payment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<SupplierPaymentInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.supplier_payments.create").await {
            Ok(v) => v,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.payment_number.trim().is_empty()
        || input.payment_number.len() > 48
        || input.amount.is_empty()
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "payment number and amount are required",
        );
    }
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    }
    if !positive_decimal(&input.amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "amount must be a positive decimal",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "finance.supplier_payments.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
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
    let supplier = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM suppliers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.supplier_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(supplier, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active supplier not found in this tenant",
        );
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO supplier_payments(id,tenant_id,supplier_id,payment_number,currency,amount,paid_on,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7,$8)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(input.supplier_id)
    .bind(input.payment_number.trim())
    .bind(&currency)
    .bind(&input.amount)
    .bind(input.paid_on.as_str())
    .bind(p.user_id)
    .execute(&mut *tx)
    .await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "payment number or header violates tenant constraints",
        );
    }
    let body = json!({
        "id": id,
        "payment_number": input.payment_number.trim(),
        "supplier_id": input.supplier_id,
        "currency": currency,
        "amount": input.amount,
        "status": "DRAFT",
    });
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "supplier_payment.created",
        "supplier_payment",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

// `approval_status` is an AP-only control: it exists on supplier_payments (0035) but not on
// customer_receipts, so selecting it unconditionally made every receipt posting fail with 42703.
fn settlement_header_sql(table: &str, party_col: &str, date_col: &str, receipt: bool) -> String {
    let approval_col = if receipt { "" } else { ",approval_status" };
    format!(
        "SELECT {party_col} AS party_id,currency,amount::text,status{approval_col},{date_col}::text AS effective_date,posted_journal_id FROM {table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )
}

async fn post_settlement(
    state: AppState,
    headers: HeaderMap,
    document_id: Uuid,
    mut input: SettlementInput,
    receipt: bool,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let (
        table,
        party_col,
        date_col,
        alloc_table,
        alloc_doc_col,
        invoice_table,
        invoice_party_col,
        permission,
        entity,
    ) = if receipt {
        (
            "customer_receipts",
            "customer_id",
            "received_on",
            "customer_receipt_allocations",
            "receipt_id",
            "sales_invoices",
            "customer_id",
            "finance.customer_receipts.post",
            "customer_receipt",
        )
    } else {
        (
            "supplier_payments",
            "supplier_id",
            "paid_on",
            "supplier_payment_allocations",
            "payment_id",
            "supplier_invoices",
            "supplier_id",
            "finance.supplier_payments.post",
            "supplier_payment",
        )
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    if input.allocations.is_empty()
        || input.allocations.len() > 500
        || input
            .allocations
            .iter()
            .any(|allocation| !positive_decimal(&allocation.amount))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "one to 500 positive decimal allocations are required",
        );
    }
    let mut seen = HashSet::new();
    if input.allocations.iter().any(|a| !seen.insert(a.invoice_id)) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "duplicate invoice allocations are not allowed",
        );
    }
    input.allocations.sort_by_key(|a| a.invoice_id);

    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, permission) {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({
        "operation": "post_settlement",
        "kind": entity,
        "document_id": document_id,
        "bank_account_id": input.bank_account_id,
        "control_account_id": input.control_account_id,
        "period_id": input.period_id,
        "allocations": input.allocations.iter().map(|a| json!({"invoice_id":a.invoice_id,"amount":a.amount})).collect::<Vec<_>>()
    });
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(v) => v,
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

    let header_sql = settlement_header_sql(table, party_col, date_col, receipt);
    let header = sqlx::query(sqlx::AssertSqlSafe(header_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(document_id)
        .fetch_optional(&mut *tx)
        .await;
    let header = match header {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "settlement document not found");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "settlement document unavailable",
            );
        }
    };
    if header.get::<String, _>("status") != "DRAFT"
        || header
            .try_get::<Option<Uuid>, _>("posted_journal_id")
            .ok()
            .flatten()
            .is_some()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only an unposted draft settlement can be posted",
        );
    }
    let party: Uuid = header.get("party_id");
    let currency: String = header.get("currency");
    let total: String = header.get("amount");
    let effective_date: String = header.get("effective_date");

    // AP payment control: a supplier payment must be approved before posting (or be
    // auto-approvable below the configured threshold). Other settlement kinds are unaffected.
    if table == "supplier_payments" {
        let approval_status: String = header.get("approval_status");
        if approval_status != "APPROVED" {
            if approval_status == "HELD" {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "payment is on hold and cannot be posted",
                );
            }
            if approval_status == "REJECTED" {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "payment was rejected and cannot be posted",
                );
            }
            // PENDING: auto-approve only when no active rule requires approval for this amount.
            let auto_approvable = sqlx::query_scalar::<_, bool>(
                "SELECT NOT EXISTS(SELECT 1 FROM ap_payment_approval_rules
                                  WHERE tenant_id=$1 AND is_active=true
                                    AND min_amount <= $2::numeric AND max_amount >= $2::numeric
                                    AND NOT auto_approve)",
            )
            .bind(principal.tenant_id)
            .bind(&total)
            .fetch_one(&mut *tx)
            .await;
            if !matches!(auto_approvable, Ok(true)) {
                return domain::error_response(
                    StatusCode::FORBIDDEN,
                    "payment requires approval before posting",
                );
            }
        }
    }

    let allocation_amounts: Vec<String> =
        input.allocations.iter().map(|a| a.amount.clone()).collect();
    let sum = sqlx::query_scalar::<_, bool>(
        "SELECT COALESCE(SUM(amount::numeric),0) = $1::numeric AND bool_and(amount::numeric > 0) FROM unnest($2::text[]) AS amounts(amount)"
    )
        .bind(&total)
        .bind(&allocation_amounts)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(sum, Ok(true)) {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "allocations must be positive and total exactly the settlement amount",
        );
    }

    let bank = sqlx::query(
        "SELECT ba.currency,ba.ledger_account_id,a.account_type,a.is_active FROM bank_accounts ba JOIN accounts a ON a.tenant_id=ba.tenant_id AND a.id=ba.ledger_account_id WHERE ba.tenant_id=$1 AND ba.id=$2 AND ba.is_active=true FOR UPDATE OF ba,a"
    )
        .bind(principal.tenant_id).bind(input.bank_account_id).fetch_optional(&mut *tx).await;
    let bank = match bank {
        Ok(Some(row)) => row,
        _ => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "active bank account with a mapped ledger account is required",
            );
        }
    };
    if bank.get::<String, _>("currency") != currency
        || bank.get::<String, _>("account_type") != "ASSET"
        || !bank.get::<bool, _>("is_active")
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bank account currency or ledger account type is incompatible",
        );
    }
    let bank_ledger: Uuid = bank.get("ledger_account_id");

    let control = sqlx::query(
        "SELECT account_type,is_active FROM accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.control_account_id)
    .fetch_optional(&mut *tx)
    .await;
    let expected_control_type = if receipt { "ASSET" } else { "LIABILITY" };
    if !matches!(control, Ok(Some(ref row)) if row.get::<String,_>("account_type")==expected_control_type && row.get::<bool,_>("is_active"))
        || input.control_account_id == bank_ledger
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "control account must be active, tenant-local and of the correct account type",
        );
    }

    let period = sqlx::query(
        "SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )
        .bind(principal.tenant_id).bind(input.period_id).bind(&effective_date).fetch_optional(&mut *tx).await;
    if !matches!(period, Ok(Some(ref row)) if row.get::<String,_>("status")=="OPEN" && row.get::<bool,_>("date_valid"))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "accounting period is closed or does not contain the settlement date",
        );
    }

    for allocation in &input.allocations {
        let invoice_sql = format!(
            "SELECT total_amount::text,currency,status,{invoice_party_col} AS party_id FROM {invoice_table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
        );
        let invoice = sqlx::query(sqlx::AssertSqlSafe(invoice_sql.as_str()))
            .bind(principal.tenant_id)
            .bind(allocation.invoice_id)
            .fetch_optional(&mut *tx)
            .await;
        let invoice = match invoice {
            Ok(Some(row)) => row,
            _ => {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "allocated invoice not found in this tenant",
                );
            }
        };
        if invoice.get::<String, _>("status") != "POSTED"
            || invoice.get::<Uuid, _>("party_id") != party
            || invoice.get::<String, _>("currency") != currency
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "allocation invoice must be posted and match party and currency",
            );
        }
        let allocated_sql = if receipt {
            "SELECT COALESCE(SUM(a.amount),0)::text FROM customer_receipt_allocations a JOIN customer_receipts d ON d.tenant_id=a.tenant_id AND d.id=a.receipt_id WHERE a.tenant_id=$1 AND a.invoice_id=$2 AND d.status='POSTED'"
        } else {
            "SELECT COALESCE(SUM(a.amount),0)::text FROM supplier_payment_allocations a JOIN supplier_payments d ON d.tenant_id=a.tenant_id AND d.id=a.payment_id WHERE a.tenant_id=$1 AND a.invoice_id=$2 AND d.status='POSTED'"
        };
        let already: String = match sqlx::query_scalar(allocated_sql)
            .bind(principal.tenant_id)
            .bind(allocation.invoice_id)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "prior allocations unavailable",
                );
            }
        };
        let within_balance =
            sqlx::query_scalar::<_, bool>("SELECT $1::numeric <= $2::numeric - $3::numeric")
                .bind(&allocation.amount)
                .bind(invoice.get::<String, _>("total_amount"))
                .bind(already)
                .fetch_one(&mut *tx)
                .await;
        if !matches!(within_balance, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "allocation exceeds the invoice's remaining outstanding balance",
            );
        }
    }

    let journal_id = Uuid::new_v4();
    let journal_number = format!("AUTO-{}", journal_id.simple());
    let description = if receipt {
        "Customer receipt settlement"
    } else {
        "Supplier payment settlement"
    };
    if sqlx::query(
        "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8)"
    )
        .bind(journal_id).bind(principal.tenant_id).bind(input.period_id).bind(principal.user_id)
        .bind(journal_number).bind(&effective_date).bind(description).bind(&currency)
        .execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "settlement journal could not be created");
    }
    let (debit_account, credit_account) = if receipt {
        (bank_ledger, input.control_account_id)
    } else {
        (input.control_account_id, bank_ledger)
    };
    let (debit, credit) = if receipt {
        (total.as_str(), "0")
    } else {
        ("0", total.as_str())
    };
    let (debit2, credit2) = if receipt {
        ("0", total.as_str())
    } else {
        (total.as_str(), "0")
    };
    for (index, (account_id, debit_value, credit_value)) in [
        (debit_account, debit, credit),
        (credit_account, debit2, credit2),
    ]
    .iter()
    .enumerate()
    {
        if sqlx::query(
            "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)"
        )
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(journal_id).bind(account_id)
            .bind((index + 1) as i32).bind(description).bind(debit_value).bind(credit_value)
            .execute(&mut *tx).await.is_err()
        {
            return domain::error_response(StatusCode::CONFLICT, "settlement journal line rejected");
        }
    }
    if sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'")
        .bind(principal.tenant_id).bind(journal_id).execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "balanced settlement journal validation failed");
    }

    for allocation in &input.allocations {
        let insert = format!(
            "INSERT INTO {alloc_table}(id,tenant_id,{alloc_doc_col},invoice_id,amount) VALUES($1,$2,$3,$4,$5::numeric)"
        );
        if sqlx::query(sqlx::AssertSqlSafe(insert.as_str()))
            .bind(Uuid::new_v4())
            .bind(principal.tenant_id)
            .bind(document_id)
            .bind(allocation.invoice_id)
            .bind(&allocation.amount)
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return domain::error_response(StatusCode::CONFLICT, "invoice allocation rejected");
        }
    }
    let update = format!(
        "UPDATE {table} SET status='POSTED',bank_account_id=$3,posted_journal_id=$4 WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
    );
    if !sqlx::query(sqlx::AssertSqlSafe(update.as_str()))
        .bind(principal.tenant_id)
        .bind(document_id)
        .bind(input.bank_account_id)
        .bind(journal_id)
        .execute(&mut *tx)
        .await
        .map(|r| r.rows_affected() == 1)
        .unwrap_or(false)
    {
        return domain::error_response(StatusCode::CONFLICT, "settlement state transition failed");
    }
    let body = json!({
        "id": document_id,
        "status": "POSTED",
        "journal_id": journal_id,
        "bank_account_id": input.bank_account_id,
        "allocated_amount": total,
        "allocation_count": input.allocations.len()
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "settlement.posted",
        entity,
        document_id,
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

#[cfg(test)]
mod tests {
    use super::{positive_decimal, settlement_header_sql};

    #[test]
    fn settlement_header_query_only_selects_approval_status_for_supplier_payments() {
        let receipt =
            settlement_header_sql("customer_receipts", "customer_id", "received_on", true);
        assert!(!receipt.contains("approval_status"));
        let payment = settlement_header_sql("supplier_payments", "supplier_id", "paid_on", false);
        assert!(payment.contains("approval_status"));
    }

    #[test]
    fn settlement_allocations_match_numeric_20_4_storage_precision() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("1250.2500"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("0.0000"));
        assert!(!positive_decimal("1.00001"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("-1.00"));
        assert!(!positive_decimal("+1.00"));
        assert!(!positive_decimal(".25"));
        assert!(!positive_decimal("1."));
        assert!(!positive_decimal("12345678901234567"));
    }
}

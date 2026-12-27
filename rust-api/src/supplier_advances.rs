use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Debug, Deserialize)]
struct CreateAdvance {
    supplier_id: Uuid,
    advance_number: String,
    currency: String,
    amount: String,
}

#[derive(Debug, Deserialize)]
struct PayAdvance {
    bank_account_id: Uuid,
    advance_account_id: Uuid,
    period_id: Uuid,
    paid_on: String,
}

#[derive(Debug, Deserialize)]
struct ApplyAdvance {
    invoice_id: Uuid,
    amount: String,
    period_id: Uuid,
    applied_on: String,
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
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction
            .is_some_and(|f| f.is_empty() || f.len() > 4 || !f.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    whole.bytes().any(|b| b != b'0') || fraction.is_some_and(|f| f.bytes().any(|b| b != b'0'))
}

fn currency(value: &str) -> Option<String> {
    let value = value.to_uppercase();
    (value.len() == 3 && value.bytes().all(|b| b.is_ascii_uppercase())).then_some(value)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/finance/supplier-advances",
            get(list_advances).post(create_advance),
        )
        .route(
            "/finance/supplier-advances/{advance_id}/approve",
            post(approve_advance),
        )
        .route(
            "/finance/supplier-advances/{advance_id}/pay",
            post(pay_advance),
        )
        .route(
            "/finance/supplier-advances/{advance_id}/apply",
            post(apply_advance),
        )
}

async fn list_advances(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.supplier_advances.read").await
    {
        Ok(p) => p,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(t) => t,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    if let Err(s) = domain::authorize_principal(&principal, "finance.supplier_advances.read") {
        return domain::error_response(s, "authorization failed");
    }
    let rows = sqlx::query("SELECT id,advance_number,supplier_id,currency,amount::text,status,requested_by,approved_by,paid_on::text,posted_journal_id FROM supplier_advances WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"), "advance_number":r.get::<String,_>("advance_number"),
            "supplier_id":r.get::<Uuid,_>("supplier_id"), "currency":r.get::<String,_>("currency"),
            "amount":r.get::<String,_>("amount"), "status":r.get::<String,_>("status"),
            "requested_by":r.get::<Uuid,_>("requested_by"), "approved_by":r.try_get::<Option<Uuid>,_>("approved_by").ok().flatten(),
            "paid_on":r.try_get::<Option<String>,_>("paid_on").ok().flatten(),
            "posted_journal_id":r.try_get::<Option<Uuid>,_>("posted_journal_id").ok().flatten()
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "supplier advances unavailable"),
    }
}

async fn create_advance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateAdvance>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.supplier_advances.create").await {
            Ok(p) => p,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "Idempotency-Key required"),
    };
    let currency = match currency(&input.currency) {
        Some(v) => v,
        None => return domain::error_response(StatusCode::BAD_REQUEST, "invalid currency"),
    };
    if input.advance_number.trim().is_empty()
        || input.advance_number.trim().chars().count() > 48
        || !positive_decimal(&input.amount)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "advance number and positive amount are required",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(t) => t,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "finance.supplier_advances.create") {
            Ok(p) => p,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let request = json!({"operation":"create_supplier_advance","supplier_id":input.supplier_id,"advance_number":input.advance_number.trim(),"currency":currency,"amount":input.amount});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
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
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO supplier_advances(id,tenant_id,supplier_id,advance_number,currency,amount,status,requested_by) VALUES($1,$2,$3,$4,$5,$6::numeric,'REQUESTED',$7)")
        .bind(id).bind(principal.tenant_id).bind(input.supplier_id).bind(input.advance_number.trim()).bind(&currency).bind(&input.amount).bind(principal.user_id)
        .execute(&mut *tx).await.is_err() {
        return domain::error_response(StatusCode::CONFLICT, "supplier or advance number is invalid or already exists");
    }
    let body = json!({"id":id,"advance_number":input.advance_number.trim(),"supplier_id":input.supplier_id,"currency":currency,"amount":input.amount,"status":"REQUESTED"});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier_advance.requested",
        "supplier_advance",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, body.clone())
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

async fn approve_advance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(advance_id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.supplier_advances.approve").await {
            Ok(p) => p,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "Idempotency-Key required"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(t) => t,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let principal =
        match domain::authorize_principal(&principal, "finance.supplier_advances.approve") {
            Ok(p) => p,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let req = json!({"operation":"approve_supplier_advance","advance_id":advance_id});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &req).await {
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
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let row = match sqlx::query("SELECT status,requested_by,advance_number FROM supplier_advances WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(principal.tenant_id).bind(advance_id).fetch_optional(&mut *tx).await {
        Ok(Some(r))=>r, Ok(None)=>return domain::error_response(StatusCode::NOT_FOUND,"supplier advance not found"), Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")
    };
    if row.get::<String, _>("status") != "REQUESTED"
        || row.get::<Uuid, _>("requested_by") == principal.user_id
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "advance must be requested by another user before approval",
        );
    }
    if sqlx::query("UPDATE supplier_advances SET status='APPROVED',approved_by=$3,approved_at=now() WHERE tenant_id=$1 AND id=$2 AND status='REQUESTED'")
        .bind(principal.tenant_id).bind(advance_id).bind(principal.user_id).execute(&mut *tx).await.map(|r|r.rows_affected()!=1).unwrap_or(true) {
        return domain::error_response(StatusCode::CONFLICT,"supplier advance approval failed");
    }
    let body = json!({"id":advance_id,"advance_number":row.get::<String,_>("advance_number"),"status":"APPROVED"});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier_advance.approved",
        "supplier_advance",
        advance_id,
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
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(body).into_response()
}

async fn pay_advance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(advance_id): Path<Uuid>,
    Json(input): Json<PayAdvance>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.supplier_advances.pay").await
    {
        Ok(p) => p,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "Idempotency-Key required"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(t) => t,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.supplier_advances.pay") {
        Ok(p) => p,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let req = json!({"operation":"pay_supplier_advance","advance_id":advance_id,"bank_account_id":input.bank_account_id,"advance_account_id":input.advance_account_id,"period_id":input.period_id,"paid_on":input.paid_on});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &req).await {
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
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let advance=match sqlx::query("SELECT supplier_id,advance_number,currency,amount::text,status FROM supplier_advances WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(principal.tenant_id).bind(advance_id).fetch_optional(&mut *tx).await{
        Ok(Some(r))=>r,Ok(None)=>return domain::error_response(StatusCode::NOT_FOUND,"supplier advance not found"),Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")
    };
    if advance.get::<String, _>("status") != "APPROVED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only approved supplier advances can be paid",
        );
    }
    let currency: String = advance.get("currency");
    let amount: String = advance.get("amount");
    let bank=match sqlx::query("SELECT ba.currency,ba.ledger_account_id,a.account_type,a.is_active FROM bank_accounts ba JOIN accounts a ON a.tenant_id=ba.tenant_id AND a.id=ba.ledger_account_id WHERE ba.tenant_id=$1 AND ba.id=$2 AND ba.is_active=true FOR UPDATE OF ba,a").bind(principal.tenant_id).bind(input.bank_account_id).fetch_optional(&mut *tx).await{
        Ok(Some(r))=>r,_=>return domain::error_response(StatusCode::CONFLICT,"active bank account with mapped ledger account is required")
    };
    if bank.get::<String, _>("currency") != currency
        || bank.get::<String, _>("account_type") != "ASSET"
        || !bank.get::<bool, _>("is_active")
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bank account currency or ledger mapping is incompatible",
        );
    }
    let bank_ledger: Uuid = bank.get("ledger_account_id");
    let advance_account = match sqlx::query(
        "SELECT account_type,is_active FROM accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.advance_account_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(r))
            if r.get::<String, _>("account_type") == "ASSET" && r.get::<bool, _>("is_active") =>
        {
            input.advance_account_id
        }
        _ => {
            return domain::error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "an active tenant-local supplier advance asset account is required",
            );
        }
    };
    if advance_account == bank_ledger {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "supplier advance and bank accounts must differ",
        );
    }
    let period=sqlx::query("SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(principal.tenant_id).bind(input.period_id).bind(&input.paid_on).fetch_optional(&mut *tx).await;
    if !matches!(period,Ok(Some(ref r)) if r.get::<String,_>("status")=="OPEN" && r.get::<bool,_>("date_valid"))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "open accounting period containing payment date is required",
        );
    }
    let journal_id = Uuid::new_v4();
    let journal_number = format!("ADV-PAY-{}", journal_id.simple());
    if sqlx::query("INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,'Supplier advance payment',$7)")
        .bind(journal_id).bind(principal.tenant_id).bind(input.period_id).bind(principal.user_id).bind(journal_number).bind(&input.paid_on).bind(&currency).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"advance payment journal could not be created");}
    for (n, (account, debit, credit)) in [
        (advance_account, amount.as_str(), "0"),
        (bank_ledger, "0", amount.as_str()),
    ]
    .iter()
    .enumerate()
    {
        if sqlx::query("INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,'Supplier advance payment',$6::numeric,$7::numeric)")
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(journal_id).bind(account).bind((n+1) as i32).bind(debit).bind(credit).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"advance payment journal line rejected");}
    }
    if sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'").bind(principal.tenant_id).bind(journal_id).execute(&mut *tx).await.map(|r|r.rows_affected()!=1).unwrap_or(true){return domain::error_response(StatusCode::CONFLICT,"advance payment journal posting failed");}
    if sqlx::query("UPDATE supplier_advances SET status='PAID',bank_account_id=$3,advance_account_id=$4,paid_on=$5::date,posted_journal_id=$6 WHERE tenant_id=$1 AND id=$2 AND status='APPROVED'")
        .bind(principal.tenant_id).bind(advance_id).bind(input.bank_account_id).bind(advance_account).bind(&input.paid_on).bind(journal_id).execute(&mut *tx).await.map(|r|r.rows_affected()!=1).unwrap_or(true){return domain::error_response(StatusCode::CONFLICT,"advance payment state transition failed");}
    let body = json!({"id":advance_id,"status":"PAID","journal_id":journal_id,"bank_account_id":input.bank_account_id,"amount":amount,"currency":currency});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier_advance.paid",
        "supplier_advance",
        advance_id,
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
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(body).into_response()
}

async fn apply_advance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(advance_id): Path<Uuid>,
    Json(input): Json<ApplyAdvance>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal =
        match domain::authorize(&headers, &pool, "finance.supplier_advances.apply").await {
            Ok(p) => p,
            Err(s) => return domain::error_response(s, "authorization failed"),
        };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "Idempotency-Key required"),
    };
    if !positive_decimal(&input.amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "positive application amount is required",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(t) => t,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "finance.supplier_advances.apply")
    {
        Ok(p) => p,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let req = json!({"operation":"apply_supplier_advance","advance_id":advance_id,"invoice_id":input.invoice_id,"amount":input.amount,"period_id":input.period_id,"applied_on":input.applied_on});
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &req).await {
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
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let advance=match sqlx::query("SELECT supplier_id,currency,amount::text,status,advance_account_id FROM supplier_advances WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(principal.tenant_id).bind(advance_id).fetch_optional(&mut *tx).await{
        Ok(Some(r))=>r,Ok(None)=>return domain::error_response(StatusCode::NOT_FOUND,"supplier advance not found"),Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")
    };
    let status: String = advance.get("status");
    if !matches!(status.as_str(), "PAID" | "PARTIALLY_APPLIED") {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only paid advances with remaining balance can be applied",
        );
    }
    let supplier: Uuid = advance.get("supplier_id");
    let currency: String = advance.get("currency");
    let advance_account: Uuid = match advance.try_get("advance_account_id") {
        Ok(Some(v)) => v,
        _ => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "paid advance has no advance asset account",
            );
        }
    };
    let invoice=match sqlx::query("SELECT supplier_id,currency,total_amount::text,status,posted_journal_id FROM supplier_invoices WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(principal.tenant_id).bind(input.invoice_id).fetch_optional(&mut *tx).await{
        Ok(Some(r))=>r,Ok(None)=>return domain::error_response(StatusCode::NOT_FOUND,"supplier invoice not found"),Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")
    };
    if invoice.get::<String, _>("status") != "POSTED"
        || invoice.get::<Uuid, _>("supplier_id") != supplier
        || invoice.get::<String, _>("currency") != currency
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "application invoice must be posted and match supplier and currency",
        );
    }
    let already_paid=match sqlx::query_scalar::<_,String>("SELECT COALESCE(SUM(a.amount),0)::text FROM supplier_payment_allocations a JOIN supplier_payments p ON p.tenant_id=a.tenant_id AND p.id=a.payment_id WHERE a.tenant_id=$1 AND a.invoice_id=$2 AND p.status='POSTED'").bind(principal.tenant_id).bind(input.invoice_id).fetch_one(&mut *tx).await{Ok(v)=>v,Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"supplier payment allocations unavailable")};
    let already_advanced=match sqlx::query_scalar::<_,String>("SELECT COALESCE(SUM(amount),0)::text FROM supplier_advance_allocations WHERE tenant_id=$1 AND invoice_id=$2").bind(principal.tenant_id).bind(input.invoice_id).fetch_one(&mut *tx).await{Ok(v)=>v,Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"supplier advance allocations unavailable")};
    let remaining =
        match sqlx::query_scalar::<_, String>("SELECT ($1::numeric-$2::numeric-$3::numeric)::text")
            .bind(invoice.get::<String, _>("total_amount"))
            .bind(&already_paid)
            .bind(&already_advanced)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "invoice balance calculation failed",
                );
            }
        };
    let advance_applied=match sqlx::query_scalar::<_,String>("SELECT COALESCE(SUM(amount),0)::text FROM supplier_advance_allocations WHERE tenant_id=$1 AND advance_id=$2").bind(principal.tenant_id).bind(advance_id).fetch_one(&mut *tx).await{Ok(v)=>v,Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"advance balance calculation failed")};
    let within = sqlx::query_scalar::<_, bool>(
        "SELECT $1::numeric <= $2::numeric AND $1::numeric <= $3::numeric-$4::numeric",
    )
    .bind(&input.amount)
    .bind(&remaining)
    .bind(advance.get::<String, _>("amount"))
    .bind(&advance_applied)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(within, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "application exceeds invoice payable or remaining supplier advance",
        );
    }
    let period=sqlx::query("SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(principal.tenant_id).bind(input.period_id).bind(&input.applied_on).fetch_optional(&mut *tx).await;
    if !matches!(period,Ok(Some(ref r)) if r.get::<String,_>("status")=="OPEN" && r.get::<bool,_>("date_valid"))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "open accounting period containing application date is required",
        );
    }
    let invoice_journal: Uuid = match invoice.try_get("posted_journal_id") {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "posted supplier invoice has no journal",
            );
        }
    };
    let ap_rows=match sqlx::query("SELECT l.account_id FROM journal_lines l JOIN accounts a ON a.tenant_id=l.tenant_id AND a.id=l.account_id WHERE l.tenant_id=$1 AND l.journal_id=$2 AND l.credit>0 AND l.debit=0 AND a.account_type='LIABILITY' AND a.is_active=true FOR UPDATE OF a")
        .bind(principal.tenant_id).bind(invoice_journal).fetch_all(&mut *tx).await{
        Ok(rows)=>rows,Err(_)=>return domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"supplier invoice posting accounts unavailable")
    };
    if ap_rows.len() != 1 {
        return domain::error_response(
            StatusCode::CONFLICT,
            "supplier invoice must have exactly one posted AP liability credit account",
        );
    }
    let ap_account: Uuid = ap_rows[0].get("account_id");
    if ap_account == advance_account {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "AP and supplier advance accounts must differ",
        );
    }
    let journal_id = Uuid::new_v4();
    let journal_number = format!("ADV-APP-{}", journal_id.simple());
    if sqlx::query("INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,'Supplier advance application',$7)")
        .bind(journal_id).bind(principal.tenant_id).bind(input.period_id).bind(principal.user_id).bind(journal_number).bind(&input.applied_on).bind(&currency).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"advance application journal could not be created");}
    for (n, (account, debit, credit)) in [
        (ap_account, input.amount.as_str(), "0"),
        (advance_account, "0", input.amount.as_str()),
    ]
    .iter()
    .enumerate()
    {
        if sqlx::query("INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,'Supplier advance application',$6::numeric,$7::numeric)")
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(journal_id).bind(account).bind((n+1) as i32).bind(debit).bind(credit).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"advance application journal line rejected");}
    }
    if sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'").bind(principal.tenant_id).bind(journal_id).execute(&mut *tx).await.map(|r|r.rows_affected()!=1).unwrap_or(true){return domain::error_response(StatusCode::CONFLICT,"advance application journal posting failed");}
    let allocation_id = Uuid::new_v4();
    if sqlx::query("INSERT INTO supplier_advance_allocations(id,tenant_id,advance_id,invoice_id,amount,journal_id,created_by) VALUES($1,$2,$3,$4,$5::numeric,$6,$7)")
        .bind(allocation_id).bind(principal.tenant_id).bind(advance_id).bind(input.invoice_id).bind(&input.amount).bind(journal_id).bind(principal.user_id).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"advance allocation rejected");}
    let fully=sqlx::query_scalar::<_,bool>("SELECT COALESCE(SUM(amount),0)::numeric >= $2::numeric FROM supplier_advance_allocations WHERE tenant_id=$1 AND advance_id=$3").bind(principal.tenant_id).bind(advance.get::<String,_>("amount")).bind(advance_id).fetch_one(&mut *tx).await.unwrap_or(false);
    let next_status = if fully {
        "FULLY_APPLIED"
    } else {
        "PARTIALLY_APPLIED"
    };
    if sqlx::query("UPDATE supplier_advances SET status=$3 WHERE tenant_id=$1 AND id=$2")
        .bind(principal.tenant_id)
        .bind(advance_id)
        .bind(next_status)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "advance application state update failed",
        );
    }
    let body = json!({"id":advance_id,"allocation_id":allocation_id,"invoice_id":input.invoice_id,"amount":input.amount,"currency":currency,"journal_id":journal_id,"status":next_status});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "supplier_advance.applied",
        "supplier_advance",
        advance_id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, body.clone())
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
    use super::{currency, positive_decimal};

    #[test]
    fn advance_amounts_match_numeric_20_4_and_reject_non_decimal_values() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("1250.2500"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("1.00001"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("-1.00"));
    }

    #[test]
    fn advance_currency_is_three_uppercase_ascii_letters() {
        assert_eq!(currency("mmk").as_deref(), Some("MMK"));
        assert_eq!(currency("US1"), None);
        assert_eq!(currency("USDT"), None);
    }
}

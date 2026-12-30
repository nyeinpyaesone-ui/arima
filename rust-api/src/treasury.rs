use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState, domain,
    validation::{currency_or_default, valid_signed_decimal},
};

#[derive(Debug, Deserialize, Serialize)]
struct BankAccountInput {
    code: String,
    name: String,
    bank_name: String,
    account_reference: String,
    currency: Option<String>,
}
#[derive(Debug, Deserialize)]
struct LedgerMappingInput {
    ledger_account_id: Uuid,
}
#[derive(Debug, Deserialize, Serialize)]
struct StatementLineInput {
    external_reference: String,
    transaction_date: String,
    description: Option<String>,
    amount: String,
    currency: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct StatementImportInput {
    bank_account_id: Uuid,
    lines: Vec<StatementLineInput>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/treasury/bank-accounts",
            get(list_accounts).post(create_account),
        )
        .route(
            "/treasury/bank-accounts/{bank_account_id}/ledger-account",
            put(map_ledger_account),
        )
        .route(
            "/treasury/bank-statements/lines",
            get(list_statement_lines).post(import_statement_lines),
        )
        .route(
            "/treasury/bank-reconciliations",
            post(create_reconciliation),
        )
}

async fn map_ledger_account(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(bank_account_id): Path<Uuid>,
    Json(input): Json<LedgerMappingInput>,
) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "treasury.bank_accounts.map_ledger").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&h, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "treasury.bank_accounts.map_ledger") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let request =
        json!({"bank_account_id":bank_account_id,"ledger_account_id":input.ledger_account_id});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let account = sqlx::query(
        "SELECT account_type,is_active FROM accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.ledger_account_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(account, Ok(Some(ref row)) if row.get::<String,_>("account_type")=="ASSET" && row.get::<bool,_>("is_active"))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "mapped ledger account must be an active tenant-local ASSET account",
        );
    }
    let updated = sqlx::query("UPDATE bank_accounts SET ledger_account_id=$3 WHERE tenant_id=$1 AND id=$2 AND is_active=true")
        .bind(p.tenant_id).bind(bank_account_id).bind(input.ledger_account_id).execute(&mut *tx).await;
    if !matches!(updated, Ok(ref result) if result.rows_affected()==1) {
        return domain::error_response(StatusCode::NOT_FOUND, "active bank account not found");
    }
    let body =
        json!({"bank_account_id":bank_account_id,"ledger_account_id":input.ledger_account_id});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "bank_account.ledger_mapped",
        "bank_account",
        bank_account_id,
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

async fn list_accounts(State(s): State<AppState>, h: HeaderMap) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "treasury.bank_accounts.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "treasury.bank_accounts.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,code,name,bank_name,account_reference,currency,is_active FROM bank_accounts WHERE tenant_id=$1 ORDER BY code LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"bank_name":r.get::<String,_>("bank_name"),"account_reference":r.get::<String,_>("account_reference"),"currency":r.get::<String,_>("currency"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_account(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<BankAccountInput>,
) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "treasury.bank_accounts.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&h, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let currency = match currency_or_default(input.currency.as_deref()) {
        Some(currency) => currency,
        None => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "bank account fields and a three-letter currency are required",
            );
        }
    };
    if input.code.trim().is_empty()
        || input.name.trim().is_empty()
        || input.bank_name.trim().is_empty()
        || input.account_reference.trim().is_empty()
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "bank account fields and a three-letter currency are required",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "treasury.bank_accounts.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO bank_accounts(id,tenant_id,code,name,bank_name,account_reference,currency) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim()).bind(input.bank_name.trim()).bind(input.account_reference.trim()).bind(&currency).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"bank account code or data violates tenant constraints");}
    let body =
        json!({"id":id,"code":input.code.trim(),"name":input.name.trim(),"currency":currency});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "bank_account.created",
        "bank_account",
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
async fn list_statement_lines(State(s): State<AppState>, h: HeaderMap) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "treasury.bank_statements.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "treasury.bank_statements.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT id,bank_account_id,external_reference,transaction_date::text,description,amount::text,currency,reconciled FROM bank_statement_lines WHERE tenant_id=$1 ORDER BY transaction_date DESC LIMIT 1000").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"bank_account_id":r.get::<Uuid,_>("bank_account_id"),"external_reference":r.get::<String,_>("external_reference"),"transaction_date":r.get::<String,_>("transaction_date"),"description":r.get::<String,_>("description"),"amount":r.get::<String,_>("amount"),"currency":r.get::<String,_>("currency"),"reconciled":r.get::<bool,_>("reconciled")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn import_statement_lines(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<StatementImportInput>,
) -> Response {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::authorize(&h, &pool, "treasury.bank_statements.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&h, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.lines.is_empty()
        || input.lines.len() > 1000
        || input.lines.iter().any(|l| {
            l.external_reference.trim().is_empty()
                || l.external_reference.len() > 120
                || !valid_signed_decimal(&l.amount, true, false)
                || l.currency.len() != 3
                || !l.currency.bytes().all(|b| b.is_ascii_uppercase())
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "statement import requires 1..=1000 valid unique-reference non-zero amount lines",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "treasury.bank_statements.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let active = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM bank_accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.bank_account_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(active, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active bank account not found in this tenant",
        );
    }
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut ids = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let id = Uuid::new_v4();
        if sqlx::query("INSERT INTO bank_statement_lines(id,tenant_id,bank_account_id,external_reference,transaction_date,description,amount,currency) VALUES($1,$2,$3,$4,$5::date,$6,$7::numeric,$8)")
            .bind(id).bind(p.tenant_id).bind(input.bank_account_id).bind(line.external_reference.trim()).bind(&line.transaction_date).bind(line.description.as_deref().unwrap_or("")).bind(&line.amount).bind(&line.currency).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::CONFLICT,"statement line duplicate reference or invalid date, amount or currency");
        }
        ids.push(id);
    }
    let body =
        json!({"bank_account_id":input.bank_account_id,"imported_count":ids.len(),"line_ids":ids});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "bank_statement.imported",
        "bank_account",
        input.bank_account_id,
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

#[derive(Debug, Deserialize, Serialize)]
struct ReconciliationMatch {
    statement_line_id: Uuid,
    journal_line_id: Uuid,
}

#[derive(Debug, Deserialize, Serialize)]
struct ReconciliationInput {
    bank_account_id: Uuid,
    statement_start: String,
    statement_end: String,
    opening_balance: String,
    closing_balance: String,
    matches: Vec<ReconciliationMatch>,
}

fn has_duplicate_reconciliation_ids(matches: &[ReconciliationMatch]) -> bool {
    let mut statement_ids = HashSet::with_capacity(matches.len());
    let mut journal_ids = HashSet::with_capacity(matches.len());
    matches.iter().any(|entry| {
        !statement_ids.insert(entry.statement_line_id) || !journal_ids.insert(entry.journal_line_id)
    })
}

fn ledger_balance_query(inclusive_end: bool) -> String {
    let date_operator = if inclusive_end { "<=" } else { "<" };
    format!(
        "SELECT COALESCE(SUM(jl.debit-jl.credit),0)::text \
         FROM journal_lines jl \
         JOIN journal_entries je ON je.tenant_id=jl.tenant_id AND je.id=jl.journal_id \
         WHERE jl.tenant_id=$1 AND jl.account_id=$2 AND je.status='POSTED' \
           AND je.effective_date {date_operator} $3::date AND je.currency=$4"
    )
}

fn signed_ledger_amount_match_query() -> &'static str {
    "SELECT $1::numeric = $2::numeric - $3::numeric"
}

fn reconciliation_balances_match_query() -> &'static str {
    "SELECT $1::numeric=$2::numeric AND $3::numeric=$4::numeric"
}

fn statement_roll_forward_query() -> &'static str {
    "SELECT $1::numeric + COALESCE(SUM(amount),0) = $2::numeric \
     FROM bank_statement_lines \
     WHERE tenant_id=$3 AND bank_account_id=$4 \
       AND transaction_date BETWEEN $5::date AND $6::date"
}

async fn create_reconciliation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<ReconciliationInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::authorize(&headers, &pool, "treasury.bank_reconciliations.create").await {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let idempotency_key =
        match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
            Ok(value) => value,
            Err(response) => return response,
        };

    if input.statement_start.trim().is_empty()
        || input.statement_end.trim().is_empty()
        || !valid_signed_decimal(&input.opening_balance, true, true)
        || !valid_signed_decimal(&input.closing_balance, true, true)
        || input.matches.is_empty()
        || input.matches.len() > 1000
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "valid statement dates, balances and 1..=1000 matches are required",
        );
    }

    input.matches.sort_by_key(|entry| entry.statement_line_id);
    if has_duplicate_reconciliation_ids(&input.matches) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "duplicate statement or journal line matches are not allowed",
        );
    }

    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };

    let mut tx = match pool.begin().await {
        Ok(value) => value,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
        }
    };
    if sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .is_err()
        || domain::set_tenant(&mut tx, principal.tenant_id)
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "database transaction could not be initialized",
        );
    }

    let principal =
        match domain::authorize_principal(&principal, "treasury.bank_reconciliations.create") {
            Ok(value) => value,
            Err(status) => return domain::error_response(status, "authorization failed"),
        };
    let idempotency_id = match domain::claim_idempotency_or_replay(
        &mut tx,
        principal.tenant_id,
        idempotency_key,
        &request,
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };

    let bank = sqlx::query(
        "SELECT ba.ledger_account_id,ba.currency,ba.is_active,a.account_type,a.is_active AS ledger_is_active \
         FROM bank_accounts ba \
         LEFT JOIN accounts a ON a.tenant_id=ba.tenant_id AND a.id=ba.ledger_account_id \
         WHERE ba.tenant_id=$1 AND ba.id=$2 FOR UPDATE OF ba",
    )
    .bind(principal.tenant_id)
    .bind(input.bank_account_id)
    .fetch_optional(&mut *tx)
    .await;
    let bank = match bank {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "bank account not found"),
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "bank account unavailable",
            );
        }
    };
    if !bank.get::<bool, _>("is_active") {
        return domain::error_response(StatusCode::CONFLICT, "bank account is inactive");
    }
    let Some(ledger_account_id) = bank.get::<Option<Uuid>, _>("ledger_account_id") else {
        return domain::error_response(
            StatusCode::CONFLICT,
            "bank account must be mapped to a ledger account",
        );
    };
    if bank.get::<Option<String>, _>("account_type").as_deref() != Some("ASSET")
        || bank.get::<Option<bool>, _>("ledger_is_active") != Some(true)
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "bank account must map to an active tenant-local ASSET account",
        );
    }
    let bank_currency: String = bank.get("currency");

    let date_check = sqlx::query_scalar::<_, bool>("SELECT $1::date <= $2::date")
        .bind(&input.statement_start)
        .bind(&input.statement_end)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(date_check, Ok(true)) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "statement start must not be after statement end",
        );
    }

    let statement_rows = sqlx::query(
        "SELECT id,amount::text AS amount,currency,transaction_date::text AS transaction_date,reconciled \
         FROM bank_statement_lines \
         WHERE tenant_id=$1 AND bank_account_id=$2 \
           AND transaction_date BETWEEN $3::date AND $4::date \
         ORDER BY id FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.bank_account_id)
    .bind(&input.statement_start)
    .bind(&input.statement_end)
    .fetch_all(&mut *tx)
    .await;
    let statement_rows = match statement_rows {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "statement lines unavailable",
            );
        }
    };
    if statement_rows.len() != input.matches.len() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "every statement line in the period must be matched exactly once",
        );
    }

    let mut statement_map = HashMap::with_capacity(statement_rows.len());
    for row in statement_rows {
        let id: Uuid = row.get("id");
        if row.get::<bool, _>("reconciled") {
            return domain::error_response(
                StatusCode::CONFLICT,
                "statement period contains an already reconciled line",
            );
        }
        let currency: String = row.get("currency");
        if currency != bank_currency {
            return domain::error_response(
                StatusCode::CONFLICT,
                "statement line currency differs from the bank account currency",
            );
        }
        statement_map.insert(
            id,
            (
                row.get::<String, _>("amount"),
                currency,
                row.get::<String, _>("transaction_date"),
            ),
        );
    }
    if input
        .matches
        .iter()
        .any(|entry| !statement_map.contains_key(&entry.statement_line_id))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "statement line does not belong to this bank account and period",
        );
    }

    let reconciliation_id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO bank_reconciliations \
         (id,tenant_id,bank_account_id,statement_start,statement_end,opening_balance,closing_balance,status,created_by) \
         VALUES($1,$2,$3,$4::date,$5::date,$6::numeric,$7::numeric,'DRAFT',$8)",
    )
    .bind(reconciliation_id)
    .bind(principal.tenant_id)
    .bind(input.bank_account_id)
    .bind(&input.statement_start)
    .bind(&input.statement_end)
    .bind(&input.opening_balance)
    .bind(&input.closing_balance)
    .bind(principal.user_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "reconciliation header could not be created");
    }

    for entry in &input.matches {
        let (statement_amount, currency, statement_date) =
            match statement_map.get(&entry.statement_line_id) {
                Some(value) => value,
                None => {
                    return domain::error_response(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "statement line is unavailable",
                    );
                }
            };
        let journal = sqlx::query(
            "SELECT jl.debit::text AS debit,jl.credit::text AS credit, \
                    je.effective_date::text AS effective_date,je.currency \
             FROM journal_lines jl \
             JOIN journal_entries je ON je.tenant_id=jl.tenant_id AND je.id=jl.journal_id \
             WHERE jl.tenant_id=$1 AND jl.id=$2 AND jl.account_id=$3 AND je.status='POSTED' \
             FOR UPDATE OF jl,je",
        )
        .bind(principal.tenant_id)
        .bind(entry.journal_line_id)
        .bind(ledger_account_id)
        .fetch_optional(&mut *tx)
        .await;
        let journal = match journal {
            Ok(Some(row)) => row,
            Ok(None) => {
                return domain::error_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "journal line is not a posted entry for this bank ledger account",
                );
            }
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "ledger entry unavailable",
                );
            }
        };
        if journal.get::<String, _>("currency") != *currency
            || journal.get::<String, _>("effective_date") != *statement_date
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "ledger and statement dates or currencies do not match",
            );
        }
        let exact_amount = sqlx::query_scalar::<_, bool>(signed_ledger_amount_match_query())
            .bind(statement_amount)
            .bind(journal.get::<String, _>("debit"))
            .bind(journal.get::<String, _>("credit"))
            .fetch_one(&mut *tx)
            .await;
        if !matches!(exact_amount, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "statement amount does not exactly match the signed ledger movement",
            );
        }
        let already_linked = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM bank_reconciliation_lines WHERE tenant_id=$1 AND journal_line_id=$2)",
        )
        .bind(principal.tenant_id)
        .bind(entry.journal_line_id)
        .fetch_one(&mut *tx)
        .await;
        if !matches!(already_linked, Ok(false)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "ledger line has already been reconciled",
            );
        }

        if sqlx::query(
            "INSERT INTO bank_reconciliation_lines \
             (id,tenant_id,reconciliation_id,statement_line_id,journal_line_id,matched_amount) \
             VALUES($1,$2,$3,$4,$5,$6::numeric)",
        )
        .bind(Uuid::new_v4())
        .bind(principal.tenant_id)
        .bind(reconciliation_id)
        .bind(entry.statement_line_id)
        .bind(entry.journal_line_id)
        .bind(statement_amount)
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "statement or ledger line is already linked to another reconciliation",
            );
        }
        if !sqlx::query(
            "UPDATE bank_statement_lines SET reconciled=true \
             WHERE tenant_id=$1 AND id=$2 AND reconciled=false",
        )
        .bind(principal.tenant_id)
        .bind(entry.statement_line_id)
        .execute(&mut *tx)
        .await
        .map(|result| result.rows_affected() == 1)
        .unwrap_or(false)
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "statement line reconciliation state changed",
            );
        }
    }

    let opening_balance_query = ledger_balance_query(false);
    let opening_ledger =
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(opening_balance_query))
            .bind(principal.tenant_id)
            .bind(ledger_account_id)
            .bind(&input.statement_start)
            .bind(&bank_currency)
            .fetch_one(&mut *tx)
            .await;
    let closing_balance_query = ledger_balance_query(true);
    let closing_ledger =
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(closing_balance_query))
            .bind(principal.tenant_id)
            .bind(ledger_account_id)
            .bind(&input.statement_end)
            .bind(&bank_currency)
            .fetch_one(&mut *tx)
            .await;
    let (opening_ledger, closing_ledger) = match (opening_ledger, closing_ledger) {
        (Ok(opening), Ok(closing)) => (opening, closing),
        _ => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "ledger balances unavailable",
            );
        }
    };
    let balances_match = sqlx::query_scalar::<_, bool>(reconciliation_balances_match_query())
        .bind(&input.opening_balance)
        .bind(opening_ledger)
        .bind(&input.closing_balance)
        .bind(closing_ledger)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(balances_match, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "statement opening or closing balance does not reconcile to the posted general ledger",
        );
    }

    let statement_roll_forward = sqlx::query_scalar::<_, bool>(statement_roll_forward_query())
        .bind(&input.opening_balance)
        .bind(&input.closing_balance)
        .bind(principal.tenant_id)
        .bind(input.bank_account_id)
        .bind(&input.statement_start)
        .bind(&input.statement_end)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(statement_roll_forward, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "statement lines do not roll forward from opening to closing balance",
        );
    }

    if sqlx::query(
        "UPDATE bank_reconciliations SET status='COMPLETED' \
         WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'",
    )
    .bind(principal.tenant_id)
    .bind(reconciliation_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "reconciliation completion failed",
        );
    }
    let body = json!({
        "id": reconciliation_id,
        "bank_account_id": input.bank_account_id,
        "status": "COMPLETED",
        "statement_start": input.statement_start,
        "statement_end": input.statement_end,
        "opening_balance": input.opening_balance,
        "closing_balance": input.closing_balance,
        "matched_line_count": input.matches.len(),
        "ledger_account_id": ledger_account_id
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "bank_reconciliation.completed",
        "bank_reconciliation",
        reconciliation_id,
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "reconciliation transaction failed",
        );
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

#[cfg(test)]
mod reconciliation_tests {
    use super::*;

    #[test]
    fn reconciliation_matches_reject_duplicate_statement_or_journal_lines() {
        let statement = Uuid::new_v4();
        let journal = Uuid::new_v4();
        assert!(!has_duplicate_reconciliation_ids(&[
            ReconciliationMatch {
                statement_line_id: statement,
                journal_line_id: journal,
            },
            ReconciliationMatch {
                statement_line_id: Uuid::new_v4(),
                journal_line_id: Uuid::new_v4(),
            },
        ]));
        assert!(has_duplicate_reconciliation_ids(&[
            ReconciliationMatch {
                statement_line_id: statement,
                journal_line_id: Uuid::new_v4(),
            },
            ReconciliationMatch {
                statement_line_id: statement,
                journal_line_id: Uuid::new_v4(),
            },
        ]));
        assert!(has_duplicate_reconciliation_ids(&[
            ReconciliationMatch {
                statement_line_id: Uuid::new_v4(),
                journal_line_id: journal,
            },
            ReconciliationMatch {
                statement_line_id: Uuid::new_v4(),
                journal_line_id: journal,
            },
        ]));
    }

    #[test]
    fn reconciliation_balance_parser_accepts_zero_and_signed_decimal_values() {
        assert!(valid_signed_decimal("0", true, true));
        assert!(valid_signed_decimal("0.0000", true, true));
        assert!(valid_signed_decimal("-125.50", true, true));
        assert!(!valid_signed_decimal("+1.00", true, true));
        assert!(!valid_signed_decimal("1.00000", true, true));
        assert!(!valid_signed_decimal("1e3", true, true));
        assert!(!valid_signed_decimal("", true, true));
    }

    #[test]
    fn ledger_balance_query_pins_opening_and_closing_operators() {
        let opening = ledger_balance_query(false);
        assert!(
            opening.contains("effective_date < $3::date"),
            "opening query must exclude the statement-start day: {opening}"
        );
        assert!(
            !opening.contains("effective_date <= $3::date"),
            "opening query must not include the statement-start day: {opening}"
        );
        let closing = ledger_balance_query(true);
        assert!(
            closing.contains("effective_date <= $3::date"),
            "closing query must include the statement-end day: {closing}"
        );
    }

    #[tokio::test]
    async fn bank_reconciliation_ledger_and_statement_invariants_match_posted_postgres_data() {
        use sqlx::postgres::PgPoolOptions;
        use std::env;

        let url =
            env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("connect to isolated PostgreSQL");
        let mut tx = pool.begin().await.expect("begin reconciliation fixture");
        for statement in [
            "CREATE TEMP TABLE journal_entries (id uuid, tenant_id uuid, status text, effective_date date, currency text)",
            "CREATE TEMP TABLE journal_lines (id uuid, tenant_id uuid, journal_id uuid, account_id uuid, debit numeric(20,4), credit numeric(20,4))",
            "CREATE TEMP TABLE bank_statement_lines (id uuid, tenant_id uuid, bank_account_id uuid, transaction_date date, amount numeric(20,4))",
        ] {
            sqlx::query(statement)
                .execute(&mut *tx)
                .await
                .expect("create disposable reconciliation table");
        }

        let tenant = Uuid::new_v4();
        let other_tenant = Uuid::new_v4();
        let account = Uuid::new_v4();
        let bank_account = Uuid::new_v4();
        let opening_journal = Uuid::new_v4();
        let period_journal = Uuid::new_v4();
        let draft_journal = Uuid::new_v4();
        let other_tenant_journal = Uuid::new_v4();
        let wrong_currency_journal = Uuid::new_v4();

        for (journal_id, journal_tenant, status, date, currency) in [
            (opening_journal, tenant, "POSTED", "2026-11-30", "USD"),
            (period_journal, tenant, "POSTED", "2026-12-15", "USD"),
            (draft_journal, tenant, "DRAFT", "2026-12-20", "USD"),
            (
                other_tenant_journal,
                other_tenant,
                "POSTED",
                "2026-12-20",
                "USD",
            ),
            (
                wrong_currency_journal,
                tenant,
                "POSTED",
                "2026-12-20",
                "EUR",
            ),
        ] {
            sqlx::query("INSERT INTO journal_entries(id,tenant_id,status,effective_date,currency) VALUES($1,$2,$3,$4::date,$5)")
                .bind(journal_id)
                .bind(journal_tenant)
                .bind(status)
                .bind(date)
                .bind(currency)
                .execute(&mut *tx)
                .await
                .expect("insert journal header fixture");
        }
        for (journal_id, journal_tenant, debit, credit) in [
            (opening_journal, tenant, "1000.0000", "0.0000"),
            (period_journal, tenant, "250.0000", "0.0000"),
            (draft_journal, tenant, "999.0000", "0.0000"),
            (other_tenant_journal, other_tenant, "5000.0000", "0.0000"),
            (wrong_currency_journal, tenant, "3000.0000", "0.0000"),
        ] {
            sqlx::query("INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,debit,credit) VALUES($1,$2,$3,$4,$5::numeric,$6::numeric)")
                .bind(Uuid::new_v4())
                .bind(journal_tenant)
                .bind(journal_id)
                .bind(account)
                .bind(debit)
                .bind(credit)
                .execute(&mut *tx)
                .await
                .expect("insert journal line fixture");
        }

        for (statement_tenant, statement_bank, date, amount) in [
            (tenant, bank_account, "2026-12-15", "250.0000"),
            (tenant, bank_account, "2026-11-15", "50.0000"),
            (tenant, bank_account, "2027-01-01", "700.0000"),
            (tenant, Uuid::new_v4(), "2026-12-15", "800.0000"),
            (other_tenant, bank_account, "2026-12-15", "900.0000"),
        ] {
            sqlx::query("INSERT INTO bank_statement_lines(id,tenant_id,bank_account_id,transaction_date,amount) VALUES($1,$2,$3,$4::date,$5::numeric)")
                .bind(Uuid::new_v4())
                .bind(statement_tenant)
                .bind(statement_bank)
                .bind(date)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .expect("insert bank statement fixture");
        }

        let opening =
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(ledger_balance_query(false)))
                .bind(tenant)
                .bind(account)
                .bind("2026-12-01")
                .bind("USD")
                .fetch_one(&mut *tx)
                .await
                .expect("calculate opening ledger balance");
        let closing =
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(ledger_balance_query(true)))
                .bind(tenant)
                .bind(account)
                .bind("2026-12-31")
                .bind("USD")
                .fetch_one(&mut *tx)
                .await
                .expect("calculate closing ledger balance");
        assert_eq!(opening, "1000.0000");
        assert_eq!(closing, "1250.0000");

        let balances_match = sqlx::query_scalar::<_, bool>(reconciliation_balances_match_query())
            .bind("1000.0000")
            .bind(&opening)
            .bind("1250.0000")
            .bind(&closing)
            .fetch_one(&mut *tx)
            .await
            .expect("compare statement and ledger balances");
        assert!(balances_match);
        let wrong_balances = sqlx::query_scalar::<_, bool>(reconciliation_balances_match_query())
            .bind("1000.0000")
            .bind(&opening)
            .bind("1251.0000")
            .bind(&closing)
            .fetch_one(&mut *tx)
            .await
            .expect("reject mismatched statement closing balance");
        assert!(!wrong_balances);

        let statement_rolls_forward = sqlx::query_scalar::<_, bool>(statement_roll_forward_query())
            .bind("1000.0000")
            .bind("1250.0000")
            .bind(tenant)
            .bind(bank_account)
            .bind("2026-12-01")
            .bind("2026-12-31")
            .fetch_one(&mut *tx)
            .await
            .expect("calculate statement roll-forward");
        assert!(statement_rolls_forward);
        let wrong_roll_forward = sqlx::query_scalar::<_, bool>(statement_roll_forward_query())
            .bind("1000.0000")
            .bind("1251.0000")
            .bind(tenant)
            .bind(bank_account)
            .bind("2026-12-01")
            .bind("2026-12-31")
            .fetch_one(&mut *tx)
            .await
            .expect("reject incorrect statement roll-forward");
        assert!(!wrong_roll_forward);

        let positive_match = sqlx::query_scalar::<_, bool>(signed_ledger_amount_match_query())
            .bind("250.0000")
            .bind("250.0000")
            .bind("0.0000")
            .fetch_one(&mut *tx)
            .await
            .expect("match positive ledger movement");
        let negative_match = sqlx::query_scalar::<_, bool>(signed_ledger_amount_match_query())
            .bind("-50.0000")
            .bind("0.0000")
            .bind("50.0000")
            .fetch_one(&mut *tx)
            .await
            .expect("match negative ledger movement");
        let amount_mismatch = sqlx::query_scalar::<_, bool>(signed_ledger_amount_match_query())
            .bind("251.0000")
            .bind("250.0000")
            .bind("0.0000")
            .fetch_one(&mut *tx)
            .await
            .expect("reject mismatched ledger movement");
        assert!(positive_match);
        assert!(negative_match);
        assert!(!amount_mismatch);

        tx.rollback()
            .await
            .expect("rollback disposable reconciliation fixture");
        pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bank_amount_parser_accepts_signed_nonzero_decimal_values() {
        assert!(valid_signed_decimal("-125.50", true, false));
        assert!(valid_signed_decimal("125.50", true, false));
        assert!(!valid_signed_decimal("0.00", true, false));
        assert!(!valid_signed_decimal("-0", true, false));
        assert!(!valid_signed_decimal("1.00000", true, false));
        assert!(!valid_signed_decimal("-1", false, false));
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use crate::test_support::{
        connect_pools, seed_accounting_period, seed_bank_account, seed_bank_statement_lines,
        seed_identity, seed_journal_entry, seed_ledger_account, send_json,
    };
    use axum::http::StatusCode;
    use axum::{Router, http::Method};
    use serde_json::{Value, json};
    use sqlx::PgPool;
    use std::str::FromStr;
    use uuid::Uuid;

    fn reconciliation_app(runtime: PgPool) -> Router {
        Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime),
            ..AppState::default()
        })
    }

    struct ReconciliationFixture {
        bank_account: Uuid,
        statement_a: Uuid,
        statement_b: Uuid,
        journal_line_b: Uuid,
        journal_line_c: Uuid,
    }

    async fn seed_reconciliation_fixture(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
    ) -> ReconciliationFixture {
        let ledger_account = seed_ledger_account(admin, tenant, "1100", "ASSET").await;
        let offset_account = seed_ledger_account(admin, tenant, "3000", "EQUITY").await;
        let bank_account =
            seed_bank_account(admin, tenant, "BANK-001", "USD", Some(ledger_account)).await;
        let period = seed_accounting_period(
            admin,
            tenant,
            "November-December 2026",
            "2026-11-01",
            "2026-12-31",
            "OPEN",
        )
        .await;

        let journal_line_b = Uuid::new_v4();
        let journal_line_c = Uuid::new_v4();
        let _opening_journal = seed_journal_entry(
            admin,
            tenant,
            user,
            period,
            "JNL-OPEN-001",
            "2026-11-30",
            "USD",
            "POSTED",
            &[
                (ledger_account, Uuid::new_v4(), "1000.0000", "0.0000"),
                (offset_account, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        let _period_journal = seed_journal_entry(
            admin,
            tenant,
            user,
            period,
            "JNL-PERIOD-001",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger_account, journal_line_b, "250.0000", "0.0000"),
                (offset_account, Uuid::new_v4(), "0.0000", "250.0000"),
            ],
        )
        .await;
        let _closing_journal = seed_journal_entry(
            admin,
            tenant,
            user,
            period,
            "JNL-PERIOD-002",
            "2026-12-20",
            "USD",
            "POSTED",
            &[
                (ledger_account, journal_line_c, "0.0000", "50.0000"),
                (offset_account, Uuid::new_v4(), "50.0000", "0.0000"),
            ],
        )
        .await;
        let statements = seed_bank_statement_lines(
            admin,
            tenant,
            bank_account,
            &[
                ("STMT-001", "2026-12-15", "250.0000", "USD"),
                ("STMT-002", "2026-12-20", "-50.0000", "USD"),
            ],
        )
        .await;

        ReconciliationFixture {
            bank_account,
            statement_a: statements[0],
            statement_b: statements[1],
            journal_line_b,
            journal_line_c,
        }
    }

    async fn seed_foreign_tenant(admin: &PgPool) -> Uuid {
        let tenant = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO tenants(id,name,slug) VALUES($1,'Foreign tenant','foreign-' || $1::text)",
        )
        .bind(tenant)
        .execute(admin)
        .await
        .expect("seed foreign tenant");
        tenant
    }

    #[allow(clippy::too_many_arguments)]
    fn reconciliation_request(
        bank_account: Uuid,
        statement_a: Uuid,
        statement_b: Uuid,
        journal_line_b: Uuid,
        journal_line_c: Uuid,
        opening: &str,
        closing: &str,
    ) -> Value {
        json!({
            "bank_account_id": bank_account,
            "statement_start": "2026-12-01",
            "statement_end": "2026-12-31",
            "opening_balance": opening,
            "closing_balance": closing,
            "matches": [
                {"statement_line_id": statement_a, "journal_line_id": journal_line_b},
                {"statement_line_id": statement_b, "journal_line_id": journal_line_c},
            ],
        })
    }

    #[tokio::test]
    async fn create_reconciliation_success_201_completed_and_statement_lines_reconciled() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-success",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1200.0000",
        );

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-success-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(response["status"], "COMPLETED");
        assert_eq!(response["matched_line_count"], 2);
        let reconciliation_id = Uuid::from_str(
            response["id"]
                .as_str()
                .expect("reconciliation id must be a string"),
        )
        .expect("reconciliation id must be a valid uuid");

        let persisted_status: String =
            sqlx::query_scalar("SELECT status FROM bank_reconciliations WHERE id=$1")
                .bind(reconciliation_id)
                .fetch_one(&admin)
                .await
                .expect("read persisted reconciliation");
        assert_eq!(persisted_status, "COMPLETED");
        let line_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bank_reconciliation_lines WHERE reconciliation_id=$1",
        )
        .bind(reconciliation_id)
        .fetch_one(&admin)
        .await
        .expect("count reconciliation lines");
        assert_eq!(line_count, 2);
        for statement_id in [f.statement_a, f.statement_b] {
            let reconciled: bool = sqlx::query_scalar(
                "SELECT reconciled FROM bank_statement_lines WHERE id=$1 AND tenant_id=$2",
            )
            .bind(statement_id)
            .bind(tenant)
            .fetch_one(&admin)
            .await
            .expect("read statement line reconciliation flag");
            assert!(
                reconciled,
                "statement line {statement_id} must be marked reconciled"
            );
        }

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_unknown_bank_account_returns_404() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-404",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let token = identity.token.clone();

        let foreign_tenant = seed_foreign_tenant(&admin).await;
        let foreign_ledger = seed_ledger_account(&admin, foreign_tenant, "1100", "ASSET").await;
        let foreign_bank = seed_bank_account(
            &admin,
            foreign_tenant,
            "BANK-FOREIGN",
            "USD",
            Some(foreign_ledger),
        )
        .await;

        let body = json!({
            "bank_account_id": foreign_bank,
            "statement_start": "2026-12-01",
            "statement_end": "2026-12-31",
            "opening_balance": "0.0000",
            "closing_balance": "0.0000",
            "matches": [
                {"statement_line_id": Uuid::new_v4(), "journal_line_id": Uuid::new_v4()}
            ],
        });

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-404-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(response["detail"], "bank account not found");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_currency_mismatch_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-currency",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let ledger_account = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let offset_account = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let bank_account =
            seed_bank_account(&admin, tenant, "BANK-001", "USD", Some(ledger_account)).await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let _journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-CUR-001",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger_account, Uuid::new_v4(), "250.0000", "0.0000"),
                (offset_account, Uuid::new_v4(), "0.0000", "250.0000"),
            ],
        )
        .await;
        let statement_euro = seed_bank_statement_lines(
            &admin,
            tenant,
            bank_account,
            &[("STMT-EUR", "2026-12-15", "250.0000", "EUR")],
        )
        .await
        .into_iter()
        .next()
        .expect("seed statement line");

        let body = json!({
            "bank_account_id": bank_account,
            "statement_start": "2026-12-01",
            "statement_end": "2026-12-31",
            "opening_balance": "0.0000",
            "closing_balance": "0.0000",
            "matches": [{"statement_line_id": statement_euro, "journal_line_id": Uuid::new_v4()}],
        });

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-currency-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "statement line currency differs from the bank account currency"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_wrong_date_order_returns_400() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-date",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        let ledger_account = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let _bank_account =
            seed_bank_account(&admin, tenant, "BANK-001", "USD", Some(ledger_account)).await;

        let body = json!({
            "bank_account_id": _bank_account,
            "statement_start": "2026-12-31",
            "statement_end": "2026-12-01",
            "opening_balance": "0.0000",
            "closing_balance": "0.0000",
            "matches": [{"statement_line_id": Uuid::new_v4(), "journal_line_id": Uuid::new_v4()}],
        });

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-date-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            response["detail"],
            "statement start must not be after statement end"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_duplicate_match_ids_returns_400() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-duplicate",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();

        let ledger_account = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let _bank_account =
            seed_bank_account(&admin, tenant, "BANK-001", "USD", Some(ledger_account)).await;
        let statement_line = Uuid::new_v4();

        let body = json!({
            "bank_account_id": _bank_account,
            "statement_start": "2026-12-01",
            "statement_end": "2026-12-31",
            "opening_balance": "0.0000",
            "closing_balance": "0.0000",
            "matches": [
                {"statement_line_id": statement_line, "journal_line_id": Uuid::new_v4()},
                {"statement_line_id": statement_line, "journal_line_id": Uuid::new_v4()},
            ],
        });

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-duplicate-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            response["detail"],
            "duplicate statement or journal line matches are not allowed"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_already_reconciled_statement_line_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-reconciled",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        sqlx::query("UPDATE bank_statement_lines SET reconciled=true WHERE id=$1 AND tenant_id=$2")
            .bind(f.statement_a)
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("mark statement line reconciled");
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1200.0000",
        );

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-reconciled-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "statement period contains an already reconciled line"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_already_linked_journal_line_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-linked",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        let prior_reconciliation = Uuid::new_v4();
        let prior_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO bank_reconciliations(id,tenant_id,bank_account_id,statement_start,statement_end,opening_balance,closing_balance,status,created_by) VALUES($1,$2,$3,'2026-12-01'::date,'2026-12-31'::date,0::numeric,0::numeric,'COMPLETED',$4)",
        )
        .bind(prior_reconciliation)
        .bind(tenant)
        .bind(f.bank_account)
        .bind(user)
        .execute(&admin)
        .await
        .expect("seed prior reconciliation");
        sqlx::query(
            "INSERT INTO bank_reconciliation_lines(id,tenant_id,reconciliation_id,statement_line_id,journal_line_id,matched_amount) VALUES($1,$2,$3,$4,$5,'250.0000'::numeric)",
        )
        .bind(prior_line)
        .bind(tenant)
        .bind(prior_reconciliation)
        .bind(f.statement_a)
        .bind(f.journal_line_b)
        .execute(&admin)
        .await
        .expect("seed prior reconciliation line");
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1200.0000",
        );

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-linked-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "ledger line has already been reconciled"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_concurrent_same_statement_lines_one_completes() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-concurrent",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1200.0000",
        );
        let app = reconciliation_app(runtime.clone());
        // Warm the process-global JWKS cache: a valid request without an
        // idempotency key authenticates (populating the cache) and is rejected
        // with 400 before any database write.
        let (warm_status, _) = send_json(
            &app,
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            None,
            Some(body.clone()),
        )
        .await;
        assert_eq!(warm_status, StatusCode::BAD_REQUEST);
        let (first, second) = tokio::join!(
            send_json(
                &app,
                Method::POST,
                "/treasury/bank-reconciliations",
                &token,
                Some("treasury-reconcile-concurrent-a"),
                Some(body.clone()),
            ),
            send_json(
                &app,
                Method::POST,
                "/treasury/bank-reconciliations",
                &token,
                Some("treasury-reconcile-concurrent-b"),
                Some(body),
            ),
        );
        let statuses = [first.0, second.0];
        let completed = statuses
            .iter()
            .filter(|status| **status == StatusCode::CREATED)
            .count();
        assert_eq!(
            completed, 1,
            "exactly one concurrent reconciliation must complete: {statuses:?}"
        );
        assert!(
            statuses.iter().all(|status| {
                *status == StatusCode::CREATED
                    || *status == StatusCode::CONFLICT
                    || *status == StatusCode::SERVICE_UNAVAILABLE
            }),
            "unexpected concurrent outcome: {statuses:?}"
        );
        let reconciliation_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM bank_reconciliations WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("count reconciliations");
        assert_eq!(reconciliation_count, 1);
        let line_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM bank_reconciliation_lines WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("count reconciliation lines");
        assert_eq!(line_count, 2);
        for statement_id in [f.statement_a, f.statement_b] {
            let reconciled: bool = sqlx::query_scalar(
                "SELECT reconciled FROM bank_statement_lines WHERE id=$1 AND tenant_id=$2",
            )
            .bind(statement_id)
            .bind(tenant)
            .fetch_one(&admin)
            .await
            .expect("read statement line");
            assert!(
                reconciled,
                "statement line {statement_id} must be reconciled exactly once"
            );
        }

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_balance_mismatch_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-balance",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1201.0000",
        );

        let (status, response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-balance-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "statement opening or closing balance does not reconcile to the posted general ledger"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn create_reconciliation_idempotency_replay_returns_cached_201() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "treasury-reconcile-replay",
            &["treasury.bank_reconciliations.create"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let f = seed_reconciliation_fixture(&admin, tenant, user).await;
        let body = reconciliation_request(
            f.bank_account,
            f.statement_a,
            f.statement_b,
            f.journal_line_b,
            f.journal_line_c,
            "1000.0000",
            "1200.0000",
        );

        let (first_status, first_response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-replay-001"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(first_status, StatusCode::CREATED);
        assert_eq!(first_response["status"], "COMPLETED");

        let (second_status, second_response) = send_json(
            &reconciliation_app(runtime.clone()),
            Method::POST,
            "/treasury/bank-reconciliations",
            &token,
            Some("treasury-reconcile-replay-001"),
            Some(body),
        )
        .await;
        assert_eq!(second_status, StatusCode::CREATED);
        assert_eq!(second_response["status"], "COMPLETED");
        assert_eq!(first_response["id"], second_response["id"]);

        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM bank_reconciliations WHERE tenant_id=$1")
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("count reconciliations");
        assert_eq!(count, 1);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

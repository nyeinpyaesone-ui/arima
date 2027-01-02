use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::contract;
use crate::{AppState, domain};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContractCreateAccount {
    code: String,
    name: String,
    account_type: String,
}

#[derive(Deserialize)]
struct ContractAccountsParams {
    cursor: Option<String>,
    limit: Option<u8>,
}

fn derive_normal_balance(account_type: &str) -> Option<&'static str> {
    match account_type.to_uppercase().as_str() {
        "ASSET" | "EXPENSE" => Some("DEBIT"),
        "LIABILITY" | "EQUITY" | "REVENUE" => Some("CREDIT"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct AccountInput {
    code: String,
    name: String,
    account_type: String,
    normal_balance: String,
}

#[derive(Deserialize)]
struct PeriodInput {
    name: String,
    starts_on: String,
    ends_on: String,
}

#[derive(Deserialize)]
struct JournalLineInput {
    account_id: Uuid,
    description: Option<String>,
    debit: String,
    credit: String,
}

#[derive(Deserialize)]
struct JournalInput {
    period_id: Uuid,
    journal_number: String,
    effective_date: String,
    description: String,
    currency: Option<String>,
    lines: Vec<JournalLineInput>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/accounting/accounts",
            get(list_accounts).post(create_account),
        )
        .route(
            "/accounts",
            get(list_accounts_contract).post(create_account_contract),
        )
        .route("/accounting/periods", get(list_periods).post(create_period))
        .route("/accounting/periods/{period_id}/close", post(close_period))
        .route(
            "/accounting/journals",
            get(list_journals).post(create_journal),
        )
        .route("/accounting/journals/{journal_id}", get(get_journal))
        .route("/accounting/journals/{journal_id}/post", post(post_journal))
}

async fn list_accounts(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.accounts.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.accounts.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows=sqlx::query("SELECT id,code,name,account_type,normal_balance,is_active FROM accounts WHERE tenant_id=$1 ORDER BY code")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"account_type":r.get::<String,_>("account_type"),"normal_balance":r.get::<String,_>("normal_balance"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()
    }
}

async fn create_account(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<AccountInput>,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.accounts.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.code.trim().is_empty() || input.name.trim().is_empty() {
        return domain::error_response(StatusCode::BAD_REQUEST, "code and name are required")
            .into_response();
    }
    let id = Uuid::new_v4();
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.accounts.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"code":&input.code,"name":&input.name,"account_type":&input.account_type,"normal_balance":&input.normal_balance});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let result=sqlx::query("INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim()).bind(input.account_type.to_uppercase()).bind(input.normal_balance.to_uppercase()).execute(&mut *tx).await;
    if result.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "account violates tenant or account constraints",
        )
        .into_response();
    }
    let response = json!({"id":id,"code":input.code,"name":input.name,"account_type":input.account_type.to_uppercase(),"normal_balance":input.normal_balance.to_uppercase()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "account.created",
        "account",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn list_accounts_contract(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(params): Query<ContractAccountsParams>,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let limit = params.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return domain::error_response(StatusCode::BAD_REQUEST, "limit must be between 1 and 100")
            .into_response();
    }
    if let Some(cursor) = params.cursor.as_deref()
        && cursor.len() > 200
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "cursor must be at most 200 characters",
        )
        .into_response();
    }
    let principal = match domain::require_principal(&h, &pool, "accounting.accounts.read").await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "accounting.accounts.read") {
        Ok(principal) => principal,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let fetch_limit = u32::from(limit) + 1;
    let rows = sqlx::query(
        "SELECT id,code,name,account_type FROM accounts WHERE tenant_id=$1 \
         AND ($2::text IS NULL OR code > $2) ORDER BY code ASC LIMIT $3",
    )
    .bind(principal.tenant_id)
    .bind(params.cursor.as_deref())
    .bind(i64::from(fetch_limit))
    .fetch_all(&mut *tx)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let mut items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "code": row.get::<String, _>("code"),
                "name": row.get::<String, _>("name"),
                "account_type": row.get::<String, _>("account_type"),
            })
        })
        .collect();
    let next_cursor = if items.len() > usize::from(limit) {
        items.truncate(usize::from(limit));
        items.last().and_then(|item| {
            item.get("code")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
    } else {
        None
    };
    (
        StatusCode::OK,
        Json(contract::PaginationResponse { items, next_cursor }),
    )
        .into_response()
}

async fn create_account_contract(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ContractCreateAccount>,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&h, &pool, "accounting.accounts.create").await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let code = input.code.trim();
    let name = input.name.trim();
    let account_type = input.account_type.trim().to_uppercase();
    if code.is_empty() || name.is_empty() {
        return domain::error_response(StatusCode::BAD_REQUEST, "code and name are required")
            .into_response();
    }
    if code.len() > 40 || name.len() > 160 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "code must be at most 40 characters and name at most 160 characters",
        )
        .into_response();
    }
    let Some(normal_balance) = derive_normal_balance(&account_type) else {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "account_type must be one of ASSET, LIABILITY, EQUITY, REVENUE, EXPENSE",
        )
        .into_response();
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let principal = match domain::authorize_principal(&principal, "accounting.accounts.create") {
        Ok(principal) => principal,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"code": code, "name": name, "account_type": &account_type});
    let iid =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let result = sqlx::query(
        "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance) \
         VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(code)
    .bind(name)
    .bind(&account_type)
    .bind(normal_balance)
    .execute(&mut *tx)
    .await;
    if result.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "account violates tenant or account constraints",
        )
        .into_response();
    }
    let response = json!({"id": id, "code": code, "name": name, "account_type": &account_type});
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "account.created",
        "account",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn list_periods(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.periods.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows=sqlx::query("SELECT id,name,starts_on::text,ends_on::text,status FROM accounting_periods WHERE tenant_id=$1 ORDER BY starts_on DESC")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"name":r.get::<String,_>("name"),"starts_on":r.get::<String,_>("starts_on"),"ends_on":r.get::<String,_>("ends_on"),"status":r.get::<String,_>("status")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_period(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<PeriodInput>,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.periods.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"name":&input.name,"starts_on":&input.starts_on,"ends_on":&input.ends_on});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let r=sqlx::query("INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on) VALUES($1,$2,$3,$4::date,$5::date)")
        .bind(id).bind(p.tenant_id).bind(input.name.trim()).bind(&input.starts_on).bind(&input.ends_on).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(StatusCode::CONFLICT, "period dates or name are invalid")
            .into_response();
    }
    let response = json!({"id":id,"name":input.name,"starts_on":input.starts_on,"ends_on":input.ends_on,"status":"OPEN"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "accounting_period.created",
        "accounting_period",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn close_period(
    Path(period_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.close").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.periods.close") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"period_id":period_id,"operation":"close_period"});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let period = sqlx::query(
        "SELECT id,name,status FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(period_id)
    .fetch_optional(&mut *tx)
    .await;
    let period = match period {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "accounting period not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let mut status: String = period.get("status");
    let name: String = period.get("name");
    if status == "OPEN" {
        let drafts=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM journal_entries WHERE tenant_id=$1 AND period_id=$2 AND status='DRAFT'")
            .bind(p.tenant_id).bind(period_id).fetch_one(&mut *tx).await;
        if !matches!(drafts, Ok(0)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "accounting period has unposted draft journals",
            )
            .into_response();
        }
        if sqlx::query("UPDATE accounting_periods SET status='CLOSED' WHERE tenant_id=$1 AND id=$2")
            .bind(p.tenant_id)
            .bind(period_id)
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "accounting period could not be closed",
            )
            .into_response();
        }
        status = "CLOSED".to_owned();
        if domain::audit(
            &mut tx,
            p.tenant_id,
            p.user_id,
            "accounting_period.closed",
            "accounting_period",
            period_id,
            json!({"name":&name}),
        )
        .await
        .is_err()
        {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "audit write failed")
                .into_response();
        }
    }
    let response = json!({"id":period_id,"name":name,"status":status});
    if domain::complete_idempotency(&mut tx, iid, 200, response.clone())
        .await
        .is_err()
    {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "idempotency write failed")
            .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    Json(response).into_response()
}

async fn list_journals(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.journals.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows=sqlx::query("SELECT id,journal_number,effective_date::text,description,currency,status FROM journal_entries WHERE tenant_id=$1 ORDER BY effective_date DESC, journal_number")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"journal_number":r.get::<String,_>("journal_number"),"effective_date":r.get::<String,_>("effective_date"),"description":r.get::<String,_>("description"),"currency":r.get::<String,_>("currency"),"status":r.get::<String,_>("status")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn create_journal(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<JournalInput>,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.lines.len() < 2 || input.lines.len() > 500 {
        return domain::error_response(StatusCode::BAD_REQUEST, "journal requires 2 to 500 lines")
            .into_response();
    }
    let id = Uuid::new_v4();
    let currency = input
        .currency
        .clone()
        .unwrap_or_else(|| "MMK".to_string())
        .to_uppercase();
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.journals.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"period_id":input.period_id,"journal_number":&input.journal_number,"effective_date":&input.effective_date,"description":&input.description,"currency":&currency,"lines":input.lines.iter().map(|l|json!({"account_id":l.account_id,"description":&l.description,"debit":&l.debit,"credit":&l.credit})).collect::<Vec<_>>()});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let period=sqlx::query("SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(input.period_id).bind(&input.effective_date).fetch_optional(&mut *tx).await;
    let period = match period {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "accounting period not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if period.get::<String, _>("status") != "OPEN" {
        return domain::error_response(StatusCode::CONFLICT, "accounting period is closed")
            .into_response();
    }
    if !period.get::<bool, _>("date_valid") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "journal date is outside accounting period",
        )
        .into_response();
    }
    let r=sqlx::query("INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8)")
        .bind(id).bind(p.tenant_id).bind(input.period_id).bind(p.user_id).bind(input.journal_number.trim()).bind(&input.effective_date).bind(input.description.trim()).bind(&currency).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "journal header violates period, date, or uniqueness constraints",
        )
        .into_response();
    }
    for (i, line) in input.lines.iter().enumerate() {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM accounts WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(line.account_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "journal references an inactive or unavailable account",
            )
            .into_response();
        }
        let result=sqlx::query("INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind(line.account_id).bind((i+1) as i32).bind(line.description.as_deref().unwrap_or("")).bind(&line.debit).bind(&line.credit).execute(&mut *tx).await;
        if result.is_err() {
            return domain::error_response(
                StatusCode::CONFLICT,
                "journal line violates account or amount constraints",
            )
            .into_response();
        }
    }
    let response = json!({"id":id,"journal_number":input.journal_number,"status":"DRAFT","currency":currency,"line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "journal.created",
        "journal_entry",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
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
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn get_journal(
    Path(journal_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.journals.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let head=sqlx::query("SELECT id,journal_number,effective_date::text,description,currency,status FROM journal_entries WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id).bind(journal_id).fetch_optional(&mut *tx).await;
    let Some(head) = (match head {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    }) else {
        return domain::error_response(StatusCode::NOT_FOUND, "journal not found").into_response();
    };
    let rows=sqlx::query("SELECT account_id,line_number,description,debit::text,credit::text FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number")
        .bind(p.tenant_id).bind(journal_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(json!({"id":head.get::<Uuid,_>("id"),"journal_number":head.get::<String,_>("journal_number"),"effective_date":head.get::<String,_>("effective_date"),"description":head.get::<String,_>("description"),"currency":head.get::<String,_>("currency"),"status":head.get::<String,_>("status"),"lines":rows.iter().map(|r|json!({"account_id":r.get::<Uuid,_>("account_id"),"line_number":r.get::<i32,_>("line_number"),"description":r.get::<String,_>("description"),"debit":r.get::<String,_>("debit"),"credit":r.get::<String,_>("credit")})).collect::<Vec<_>>()})).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response()}
}

async fn post_journal(
    Path(journal_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let pool = match domain::require_database(&s) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.post").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::require_idempotency_key(&h, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "accounting.journals.post") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"journal_id":journal_id,"operation":"post"});
    let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let r=sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT' RETURNING id,journal_number")
        .bind(p.tenant_id).bind(journal_id).fetch_optional(&mut *tx).await;
    let row = match r {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "draft journal not found or already posted",
            )
            .into_response();
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "journal posting validation failed",
            )
            .into_response();
        }
    };
    let response = json!({"id":journal_id,"status":"POSTED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "journal.posted",
        "journal_entry",
        journal_id,
        json!({"journal_number":row.get::<String,_>("journal_number")}),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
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
    Json(response).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json, send_status_only};
    use axum::{Router, http::Method};

    #[tokio::test]
    async fn invalid_idempotency_keys_are_rejected_before_body_validation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "finance-idempotency",
            &["accounting.accounts.create"],
        )
        .await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let body = json!({
            "code": "",
            "name": "",
            "account_type": "ASSET",
            "normal_balance": "DEBIT"
        });
        let overlong = "x".repeat(201);
        for key in [None, Some("short".to_owned()), Some(overlong)] {
            let (status, response) = send_json(
                &app,
                Method::POST,
                "/accounting/accounts",
                &identity.token,
                key.as_deref(),
                Some(body.clone()),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(response["detail"], "Idempotency-Key required");
        }

        let (status, response) = send_json(
            &app,
            Method::POST,
            "/accounting/accounts",
            &identity.token,
            Some("finance-valid-key-001"),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(response["detail"], "code and name are required");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn require_principal_preserves_auth_error_details() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(&admin, "finance-auth", &[]).await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let body = json!({
            "code": "",
            "name": "",
            "account_type": "ASSET",
            "normal_balance": "DEBIT"
        });
        let (forbidden_status, forbidden) = send_json(
            &app,
            Method::POST,
            "/accounting/accounts",
            &identity.token,
            Some("finance-auth-forbidden-001"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(forbidden_status, StatusCode::FORBIDDEN);
        assert_eq!(forbidden["detail"], "permission denied");

        let (unauthorized_status, unauthorized) = send_json(
            &app,
            Method::POST,
            "/accounting/accounts",
            "not-a-jwt",
            Some("finance-auth-invalid-token-001"),
            Some(body),
        )
        .await;
        assert_eq!(unauthorized_status, StatusCode::UNAUTHORIZED);
        assert_eq!(unauthorized["detail"], "invalid access token");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[test]
    fn normal_balance_derives_from_account_type() {
        assert_eq!(derive_normal_balance("ASSET"), Some("DEBIT"));
        assert_eq!(derive_normal_balance("EXPENSE"), Some("DEBIT"));
        assert_eq!(derive_normal_balance("LIABILITY"), Some("CREDIT"));
        assert_eq!(derive_normal_balance("EQUITY"), Some("CREDIT"));
        assert_eq!(derive_normal_balance("REVENUE"), Some("CREDIT"));
        assert_eq!(derive_normal_balance("BANK"), None);
        assert_eq!(derive_normal_balance("asset"), Some("DEBIT"));
    }

    #[tokio::test]
    async fn contract_accounts_roundtrip_and_pagination() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "contract-accounts",
            &["accounting.accounts.create", "accounting.accounts.read"],
        )
        .await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        let body = json!({
            "code": "CTR-AAA",
            "name": "Contract Treasury Asset",
            "account_type": "ASSET"
        });
        let (status, created) = send_json(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0001"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["code"], "CTR-AAA");
        assert_eq!(created["account_type"], "ASSET");
        assert!(created.get("normal_balance").is_none());
        let id = created["id"]
            .as_str()
            .expect("created account carries id")
            .to_owned();

        // Idempotent replay returns the stored response with the same id.
        let (replay_status, replay) = send_json(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0001"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay["id"], id);

        // A new key with the same code conflicts.
        let (conflict_status, _) = send_json(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0002"),
            Some(body),
        )
        .await;
        assert_eq!(conflict_status, StatusCode::CONFLICT);

        // Unknown account_type is rejected before any write.
        let (bad_type_status, _) = send_json(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0003"),
            Some(json!({
                "code": "CTR-BBB",
                "name": "Contract Bad Type",
                "account_type": "BANK"
            })),
        )
        .await;
        assert_eq!(bad_type_status, StatusCode::BAD_REQUEST);

        // Unknown fields are loudly rejected, not silently dropped. The 422 body is
        // axum's default Json rejection (plain text), so assert status only.
        let unknown_field_status = send_status_only(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0004"),
            Some(json!({
                "code": "CTR-CCC",
                "name": "Contract Opening Balance",
                "account_type": "ASSET",
                "opening_balance": "100.00"
            })),
        )
        .await;
        assert_eq!(unknown_field_status, StatusCode::UNPROCESSABLE_ENTITY);

        // A second account to exercise pagination.
        let (second_status, _) = send_json(
            &app,
            Method::POST,
            "/accounts",
            &identity.token,
            Some("contract-accounts-key-0005"),
            Some(json!({
                "code": "CTR-AAB",
                "name": "Contract Payable",
                "account_type": "LIABILITY"
            })),
        )
        .await;
        assert_eq!(second_status, StatusCode::CREATED);

        // First page ordered by code; next_cursor is the last code seen.
        let (page_status, page) = send_json(
            &app,
            Method::GET,
            "/accounts?limit=1",
            &identity.token,
            None,
            None,
        )
        .await;
        assert_eq!(page_status, StatusCode::OK);
        assert_eq!(page["items"].as_array().map(Vec::len), Some(1));
        let cursor = page["next_cursor"]
            .as_str()
            .expect("next_cursor set on truncated page")
            .to_owned();

        let (page2_status, page2) = send_json(
            &app,
            Method::GET,
            &format!("/accounts?limit=10&cursor={cursor}"),
            &identity.token,
            None,
            None,
        )
        .await;
        assert_eq!(page2_status, StatusCode::OK);
        let second_page_codes: Vec<&str> = page2["items"]
            .as_array()
            .expect("items array")
            .iter()
            .filter_map(|item| item["code"].as_str())
            .collect();
        assert!(second_page_codes.contains(&"CTR-AAB"));
        assert!(!second_page_codes.contains(&cursor.as_str()));

        // limit=0 is rejected.
        let (zero_status, _) = send_json(
            &app,
            Method::GET,
            "/accounts?limit=0",
            &identity.token,
            None,
            None,
        )
        .await;
        assert_eq!(zero_status, StatusCode::BAD_REQUEST);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

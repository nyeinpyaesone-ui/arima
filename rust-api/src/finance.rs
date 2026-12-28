use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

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

async fn set_tenant(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/accounting/accounts",
            get(list_accounts).post(create_account),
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.accounts.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.accounts.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if input.code.trim().is_empty() || input.name.trim().is_empty() {
        return domain::error_response(StatusCode::BAD_REQUEST, "code and name are required")
            .into_response();
    }
    let id = Uuid::new_v4();
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    let p = match domain::authorize_principal(&p, "accounting.accounts.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"code":&input.code,"name":&input.name,"account_type":&input.account_type,"normal_balance":&input.normal_balance});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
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

async fn list_periods(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let id = Uuid::new_v4();
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    let p = match domain::authorize_principal(&p, "accounting.periods.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"name":&input.name,"starts_on":&input.starts_on,"ends_on":&input.ends_on});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.periods.close").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    let p = match domain::authorize_principal(&p, "accounting.periods.close") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"period_id":period_id,"operation":"close_period"});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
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
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    let p = match domain::authorize_principal(&p, "accounting.journals.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"period_id":input.period_id,"journal_number":&input.journal_number,"effective_date":&input.effective_date,"description":&input.description,"currency":&currency,"lines":input.lines.iter().map(|l|json!({"account_id":l.account_id,"description":&l.description,"debit":&l.debit,"credit":&l.credit})).collect::<Vec<_>>()});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.read").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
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
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match domain::require_principal(&h, &pool, "accounting.journals.post").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    if set_tenant(&mut tx, p.tenant_id).await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    let p = match domain::authorize_principal(&p, "accounting.journals.post") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"journal_id":journal_id,"operation":"post"});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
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
    use crate::test_support::{connect_pools, seed_identity, send_json};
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
}

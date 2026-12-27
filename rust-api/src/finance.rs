use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    AppState, auth,
    domain::{self, IdempotencyResult},
};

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

#[derive(Deserialize, Serialize)]
struct CreditNoteLineInput {
    item_id: Option<Uuid>,
    description: Option<String>,
    quantity: String,
    unit_price: String,
    amount: String,
}

#[derive(Deserialize, Serialize)]
struct CreditNoteInput {
    customer_id: Uuid,
    sales_invoice_id: Option<Uuid>,
    credit_note_number: String,
    currency: Option<String>,
    reason: String,
    lines: Vec<CreditNoteLineInput>,
}

fn idempotency_key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.trim().is_empty())
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn principal(
    headers: &HeaderMap,
    pool: &PgPool,
    permission: &str,
) -> Result<auth::Principal, Response> {
    let authorization = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let p = auth::authenticate(authorization, pool)
        .await
        .map_err(|e| match e {
            auth::AuthError::Configuration | auth::AuthError::Database => domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "identity service unavailable",
            ),
            auth::AuthError::InvalidToken => {
                domain::error_response(StatusCode::UNAUTHORIZED, "invalid access token")
            }
        })?;
    if !p
        .permissions
        .iter()
        .any(|v| v == permission || v == "admin:*")
    {
        return Err(domain::error_response(
            StatusCode::FORBIDDEN,
            "permission denied",
        ));
    }
    Ok(p)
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

async fn audit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
    actor: Uuid,
    action: &str,
    entity: &str,
    id: Uuid,
    data: Value,
) -> Result<(), sqlx::Error> {
    domain::audit(tx, tenant, actor, action, entity, id, data).await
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
        .route(
            "/accounting/credit-notes",
            get(list_credit_notes).post(create_credit_note),
        )
        .route(
            "/accounting/credit-notes/{credit_note_id}",
            get(get_credit_note),
        )
        .route(
            "/accounting/credit-notes/{credit_note_id}/post",
            post(post_credit_note),
        )
}

async fn list_accounts(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match principal(&h, &pool, "accounting.accounts.read").await {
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
    let p = match principal(&h, &pool, "accounting.accounts.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
    if audit(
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
    let p = match principal(&h, &pool, "accounting.periods.read").await {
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
    let p = match principal(&h, &pool, "accounting.periods.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let r=sqlx::query("INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on) VALUES($1,$2,$3,$4::date,$5::date)")
        .bind(id).bind(p.tenant_id).bind(input.name.trim()).bind(&input.starts_on).bind(&input.ends_on).execute(&mut *tx).await;
    if r.is_err() {
        return domain::error_response(StatusCode::CONFLICT, "period dates or name are invalid")
            .into_response();
    }
    let response = json!({"id":id,"name":input.name,"starts_on":input.starts_on,"ends_on":input.ends_on,"status":"OPEN"});
    if audit(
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
    let p = match principal(&h, &pool, "accounting.periods.close").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
        if audit(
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
    let p = match principal(&h, &pool, "accounting.journals.read").await {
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
    let p = match principal(&h, &pool, "accounting.journals.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
    if audit(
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
    let p = match principal(&h, &pool, "accounting.journals.read").await {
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
    let p = match principal(&h, &pool, "accounting.journals.post").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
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
    if audit(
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

async fn create_credit_note(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<CreditNoteInput>,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match principal(&h, &pool, "finance.credit_notes.create").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if input.credit_note_number.trim().is_empty()
        || input.credit_note_number.len() > 48
        || input.reason.trim().is_empty()
        || input.lines.is_empty()
        || input.lines.len() > 500
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "credit note number, reason, and 1..=500 lines are required",
        )
        .into_response();
    }
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    }
    for line in &input.lines {
        let qty: f64 = match line.quantity.parse() {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "line quantity must be a valid decimal",
                )
                .into_response();
            }
        };
        let unit_price: f64 = match line.unit_price.parse() {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "line unit price must be a valid decimal",
                )
                .into_response();
            }
        };
        let amount: f64 = match line.amount.parse() {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "line amount must be a valid decimal",
                )
                .into_response();
            }
        };
        let expected = qty * unit_price;
        if (amount - expected).abs() > 0.0001 {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "line amount must equal quantity × unit_price",
            )
            .into_response();
        }
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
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
    let p = match domain::authorize_principal(&p, "finance.credit_notes.create") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let customer_active = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM customers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.customer_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(customer_active, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active customer not found in this tenant",
        )
        .into_response();
    }
    if let Some(invoice_id) = input.sales_invoice_id {
        let invoice_posted = sqlx::query_scalar::<_, bool>(
            "SELECT status='POSTED' FROM sales_invoices WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(p.tenant_id)
        .bind(invoice_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(invoice_posted, Ok(Some(true))) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "posted sales invoice not found in this tenant",
            )
            .into_response();
        }
    }
    let credit_note_id = Uuid::new_v4();
    // Compute header totals from validated lines (amount = quantity × unit_price already checked)
    let subtotal: f64 = input
        .lines
        .iter()
        .filter_map(|l| l.amount.parse::<f64>().ok())
        .sum();
    let tax_amount = 0.0_f64;
    let total_amount = subtotal + tax_amount;
    let inserted = sqlx::query("INSERT INTO credit_notes(id,tenant_id,customer_id,sales_invoice_id,credit_note_number,currency,subtotal,tax_amount,total_amount,status,reason,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9::numeric,'DRAFT',$10,$11)")
        .bind(credit_note_id).bind(p.tenant_id).bind(input.customer_id)
        .bind(input.sales_invoice_id).bind(input.credit_note_number.trim()).bind(&currency)
        .bind(subtotal).bind(tax_amount).bind(total_amount).bind(input.reason.trim()).bind(p.user_id)
        .execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "credit note number or header is invalid",
        )
        .into_response();
    }
    let mut line_ids = Vec::new();
    for (index, line) in input.lines.iter().enumerate() {
        let line_id = Uuid::new_v4();
        if let Some(item_id) = line.item_id {
            let item_active = sqlx::query_scalar::<_, bool>(
                "SELECT is_active FROM inventory_items WHERE tenant_id=$1 AND id=$2",
            )
            .bind(p.tenant_id)
            .bind(item_id)
            .fetch_optional(&mut *tx)
            .await;
            if !matches!(item_active, Ok(Some(true))) {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "order line references an inactive or unknown item",
                )
                .into_response();
            }
        }
        let result = sqlx::query("INSERT INTO credit_note_lines(id,tenant_id,credit_note_id,line_number,item_id,description,quantity,unit_price,amount) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9::numeric)")
            .bind(line_id).bind(p.tenant_id).bind(credit_note_id).bind((index + 1) as i32)
            .bind(line.item_id).bind(line.description.as_deref().unwrap_or(""))
            .bind(&line.quantity).bind(&line.unit_price).bind(&line.amount)
            .execute(&mut *tx).await;
        if !matches!(result, Ok(ref query_result) if query_result.rows_affected() == 1) {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "credit note line violates item or amount constraints",
            )
            .into_response();
        }
        line_ids.push(line_id);
    }
    let response = json!({"id":credit_note_id,"credit_note_number":input.credit_note_number,"customer_id":input.customer_id,"currency":currency,"status":"DRAFT","line_ids":line_ids,"subtotal":subtotal.to_string(),"tax_amount":tax_amount.to_string(),"total_amount":total_amount.to_string()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "credit_note.created",
        "credit_note",
        credit_note_id,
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

async fn list_credit_notes(State(s): State<AppState>, h: HeaderMap) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match principal(&h, &pool, "finance.credit_notes.read").await {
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
    let p = match domain::authorize_principal(&p, "finance.credit_notes.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows = sqlx::query(
        "SELECT id,credit_note_number,customer_id,currency,status,reason,created_at::text FROM credit_notes WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"),"credit_note_number":r.get::<String,_>("credit_note_number"),
            "customer_id":r.get::<Uuid,_>("customer_id"),"currency":r.get::<String,_>("currency"),
            "status":r.get::<String,_>("status"),"reason":r.get::<String,_>("reason"),
            "created_at":r.get::<String,_>("created_at")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable").into_response(),
    }
}

async fn get_credit_note(
    Path(credit_note_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match principal(&h, &pool, "finance.credit_notes.read").await {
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
    let p = match domain::authorize_principal(&p, "finance.credit_notes.read") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let note = sqlx::query(
        "SELECT id,credit_note_number,customer_id,sales_invoice_id,currency,status,reason,created_at::text FROM credit_notes WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id)
    .bind(credit_note_id)
    .fetch_optional(&mut *tx)
    .await;
    let note = match note {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "credit note not found")
                .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let lines = sqlx::query(
        "SELECT id,line_number,item_id,COALESCE(description,'') AS description,quantity::text,unit_price::text,amount::text FROM credit_note_lines WHERE tenant_id=$1 AND credit_note_id=$2 ORDER BY line_number",
    )
    .bind(p.tenant_id)
    .bind(credit_note_id)
    .fetch_all(&mut *tx)
    .await;
    let lines = match lines {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    Json(json!({
        "id": note.get::<Uuid, _>("id"),
        "credit_note_number": note.get::<String, _>("credit_note_number"),
        "customer_id": note.get::<Uuid, _>("customer_id"),
        "sales_invoice_id": note.get::<Option<Uuid>, _>("sales_invoice_id"),
        "currency": note.get::<String, _>("currency"),
        "status": note.get::<String, _>("status"),
        "reason": note.get::<String, _>("reason"),
        "created_at": note.get::<String, _>("created_at"),
        "subtotal": note.get::<String, _>("subtotal"),
        "tax_amount": note.get::<String, _>("tax_amount"),
        "total_amount": note.get::<String, _>("total_amount"),
        "lines": lines.iter().map(|line| json!({
            "id": line.get::<Uuid, _>("id"),
            "line_number": line.get::<i32, _>("line_number"),
            "item_id": line.get::<Option<Uuid>, _>("item_id"),
            "description": line.get::<String, _>("description"),
            "quantity": line.get::<String, _>("quantity"),
            "unit_price": line.get::<String, _>("unit_price"),
            "amount": line.get::<String, _>("amount"),
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

async fn post_credit_note(
    Path(credit_note_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
) -> impl IntoResponse {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    };
    let p = match principal(&h, &pool, "finance.credit_notes.post").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match idempotency_key(&h) {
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
    let p = match domain::authorize_principal(&p, "finance.credit_notes.post") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let request = json!({"credit_note_id":credit_note_id,"operation":"post"});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    if let IdempotencyResult::Replay(status, b) = &claim {
        return (
            StatusCode::from_u16(*status).unwrap_or(StatusCode::OK),
            Json(b.clone()),
        )
            .into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    // Recompute header totals from posted lines and validate consistency
    let line_rows = sqlx::query(
        "SELECT quantity::numeric, unit_price::numeric, amount::numeric FROM credit_note_lines WHERE tenant_id=$1 AND credit_note_id=$2",
    )
    .bind(p.tenant_id)
    .bind(credit_note_id)
    .fetch_all(&mut *tx)
    .await;
    let line_rows = match line_rows {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "credit note lines unavailable",
            )
            .into_response();
        }
    };
    let mut computed_subtotal: f64 = 0.0;
    for lr in &line_rows {
        let qty: f64 = lr.get("quantity");
        let unit_price: f64 = lr.get("unit_price");
        let amount: f64 = lr.get("amount");
        let expected = qty * unit_price;
        if (amount - expected).abs() > 0.0001 {
            return domain::error_response(
                StatusCode::CONFLICT,
                "line amount does not equal quantity × unit_price",
            )
            .into_response();
        }
        computed_subtotal += amount;
    }
    let tax_amount = 0.0_f64;
    let total_amount = computed_subtotal + tax_amount;
    // Validate header totals match computed line totals
    let header = sqlx::query(
        "SELECT subtotal::numeric, tax_amount::numeric, total_amount::numeric FROM credit_notes WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id)
    .bind(credit_note_id)
    .fetch_optional(&mut *tx)
    .await;
    let header = match header {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "draft credit note not found or already posted",
            )
            .into_response();
        }
        Err(_) => {
            return domain::error_response(StatusCode::CONFLICT, "credit note read failed")
                .into_response();
        }
    };
    let header_subtotal: f64 = header.get("subtotal");
    let header_total: f64 = header.get("total_amount");
    if (header_subtotal - computed_subtotal).abs() > 0.0001
        || (header_total - total_amount).abs() > 0.0001
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "credit note header totals do not match line amounts",
        )
        .into_response();
    }
    let row = sqlx::query(
        "UPDATE credit_notes SET status='POSTED',posted_at=now(),subtotal=$3,tax_amount=$4,total_amount=$5 WHERE tenant_id=$1 AND id=$2 AND status='DRAFT' RETURNING id,credit_note_number",
    )
    .bind(p.tenant_id)
    .bind(credit_note_id)
    .bind(computed_subtotal)
    .bind(tax_amount)
    .bind(total_amount)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(v)) => v,
        Ok(None) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "draft credit note not found or already posted",
            )
            .into_response();
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "credit note posting validation failed",
            )
            .into_response();
        }
    };
    let response = json!({"id":credit_note_id,"credit_note_number":row.get::<String,_>("credit_note_number"),"status":"POSTED","subtotal":computed_subtotal.to_string(),"tax_amount":tax_amount.to_string(),"total_amount":total_amount.to_string()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "credit_note.posted",
        "credit_note",
        credit_note_id,
        response.clone(),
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

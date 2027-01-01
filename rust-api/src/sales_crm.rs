//! CRM pipeline entities: leads, contacts, opportunities and campaigns.
//!
//! These routes extend the existing CRM customers module with tenant-scoped
//! pipeline records. Every mutation is permission-checked, idempotent, audited
//! and emits a transactional outbox event in the same transaction.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

use crate::{AppState, domain};

use crate::validation::{currency_or_default, nonnegative_decimal, positive_decimal, valid_text};

#[derive(Debug, Deserialize, Serialize)]
struct CustomerInput {
    code: String,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    tax_identifier: Option<String>,
    credit_limit: Option<String>,
    currency: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CreateLeadInput {
    first_name: String,
    last_name: String,
    email: String,
    phone: Option<String>,
    company: Option<String>,
    source: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CreateContactInput {
    first_name: String,
    last_name: String,
    email: String,
    phone: Option<String>,
    company: Option<String>,
    job_title: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CreateOpportunityInput {
    name: String,
    description: Option<String>,
    estimated_value: String,
    probability: i32,
    expected_close_date: String,
    #[serde(default = "default_opportunity_stage")]
    stage: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct CreateCampaignInput {
    name: String,
    description: Option<String>,
    start_date: String,
    end_date: String,
    budget: String,
}

fn default_opportunity_stage() -> String {
    "PROSPECTING".to_owned()
}

fn valid_date_shape(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn valid_opportunity_stage(value: &str) -> bool {
    matches!(
        value,
        "PROSPECTING" | "QUALIFICATION" | "PROPOSAL" | "NEGOTIATION" | "CLOSED_WON" | "CLOSED_LOST"
    )
}

fn db_error_status(error: &sqlx::Error) -> StatusCode {
    match error {
        sqlx::Error::Database(db) => match db.code().as_deref() {
            Some(code) if code.starts_with("22") => StatusCode::BAD_REQUEST,
            Some("23505") => StatusCode::CONFLICT,
            Some("23502" | "23503" | "23514" | "P0001") => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        },
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn enqueue_outbox(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO integration_outbox
            (id, tenant_id, event_type, aggregate_type, aggregate_id, payload)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(event_type)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn lead_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "first_name": row.get::<String, _>("first_name"),
        "last_name": row.get::<String, _>("last_name"),
        "email": row.get::<Option<String>, _>("email"),
        "phone": row.get::<Option<String>, _>("phone"),
        "company": row.get::<Option<String>, _>("company"),
        "source": row.get::<Option<String>, _>("source"),
        "status": row.get::<String, _>("status"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    })
}

fn contact_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "first_name": row.get::<String, _>("first_name"),
        "last_name": row.get::<String, _>("last_name"),
        "email": row.get::<Option<String>, _>("email"),
        "phone": row.get::<Option<String>, _>("phone"),
        "company": row.get::<Option<String>, _>("company"),
        "job_title": row.get::<Option<String>, _>("job_title"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    })
}

fn opportunity_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "description": row.get::<Option<String>, _>("description"),
        "estimated_value": row.get::<String, _>("estimated_value"),
        "probability": row.get::<i32, _>("probability"),
        "expected_close_date": row.get::<String, _>("expected_close_date"),
        "stage": row.get::<String, _>("stage"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    })
}

fn campaign_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "description": row.get::<Option<String>, _>("description"),
        "start_date": row.get::<String, _>("start_date"),
        "end_date": row.get::<String, _>("end_date"),
        "budget": row.get::<String, _>("budget"),
        "status": row.get::<String, _>("status"),
        "created_by": row.get::<Uuid, _>("created_by"),
        "created_at": row.get::<String, _>("created_at")
    })
}

async fn list_customers(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::authorize(&headers, &pool, "crm.customers.read").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "crm.customers.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows = sqlx::query("SELECT id,code,name,email,phone,tax_identifier,credit_limit::text,currency,is_active FROM customers WHERE tenant_id=$1 ORDER BY code LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),
            "name":r.get::<String,_>("name"),"email":r.get::<Option<String>,_>("email"),
            "phone":r.get::<Option<String>,_>("phone"),"tax_identifier":r.get::<Option<String>,_>("tax_identifier"),
            "credit_limit":r.get::<String,_>("credit_limit"),"currency":r.get::<String,_>("currency"),
            "is_active":r.get::<bool,_>("is_active")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

async fn create_customer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CustomerInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::authorize(&headers, &pool, "crm.customers.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.code.trim().is_empty()
        || input.code.len() > 40
        || input.name.trim().is_empty()
        || input.name.len() > 180
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "customer code and name are required and must fit their limits",
        );
    }
    let Some(currency) = currency_or_default(input.currency.as_deref()) else {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    };
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "crm.customers.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO customers(id,tenant_id,code,name,email,phone,tax_identifier,credit_limit,currency) VALUES($1,$2,$3,$4,$5,$6,$7,$8::numeric,$9)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim())
        .bind(input.email.as_deref()).bind(input.phone.as_deref()).bind(input.tax_identifier.as_deref())
        .bind(input.credit_limit.as_deref().unwrap_or("0")).bind(&currency).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "customer code or credit limit violates tenant constraints",
        );
    }
    let body = json!({"id":id,"code":input.code.trim(),"name":input.name.trim(),"currency":currency,"is_active":true});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "customer.created",
        "customer",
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

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/crm/customers", get(list_customers).post(create_customer))
        .route("/crm/leads", get(list_leads).post(create_lead))
        .route("/crm/leads/{lead_id}", get(get_lead))
        .route("/crm/contacts", get(list_contacts).post(create_contact))
        .route("/crm/contacts/{contact_id}", get(get_contact))
        .route(
            "/crm/opportunities",
            get(list_opportunities).post(create_opportunity),
        )
        .route("/crm/opportunities/{opportunity_id}", get(get_opportunity))
        .route("/crm/campaigns", get(list_campaigns).post(create_campaign))
        .route("/crm/campaigns/{campaign_id}", get(get_campaign))
}

async fn list_leads(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.leads.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.leads.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, first_name, last_name, email, phone, company, source, status,
                created_by, created_at::text AS created_at
           FROM crm_leads
          WHERE tenant_id = $1
          ORDER BY created_at DESC, id DESC
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "lead query failed");
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(lead_json).collect())).into_response()
}

async fn get_lead(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(lead_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.leads.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.leads.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, first_name, last_name, email, phone, company, source, status,
                created_by, created_at::text AS created_at
           FROM crm_leads
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "lead not found"),
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "lead query failed");
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(lead_json(&row)).into_response()
}

async fn create_lead(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateLeadInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.leads.create").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let first_name = input.first_name.trim();
    let last_name = input.last_name.trim();
    let email = input.email.trim();
    let phone = input.phone.as_deref().map(str::trim);
    let company = input.company.as_deref().map(str::trim);
    let source = input.source.as_deref().map(str::trim);
    if !valid_text(first_name, 100)
        || last_name.len() > 100
        || !valid_text(email, 320)
        || phone.is_some_and(|value| value.len() > 40)
        || company.is_some_and(|value| value.len() > 180)
        || source.is_some_and(|value| value.len() > 60)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "lead fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.leads.create") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO crm_leads
            (id, tenant_id, first_name, last_name, email, phone, company, source, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, first_name, last_name, email, phone, company, source, status,
                   created_by, created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(first_name)
    .bind(last_name)
    .bind(email)
    .bind(phone)
    .bind(company)
    .bind(source)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(db_error_status(&error), "lead could not be created");
        }
    };
    let body = lead_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "crm.lead.created",
        "crm_lead",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "crm.lead.created",
            "crm_lead",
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
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn list_contacts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.contacts.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.contacts.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, first_name, last_name, email, phone, company, job_title,
                created_by, created_at::text AS created_at
           FROM crm_contacts
          WHERE tenant_id = $1
          ORDER BY last_name, first_name, id
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "contact query failed");
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(contact_json).collect())).into_response()
}

async fn get_contact(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(contact_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.contacts.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.contacts.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, first_name, last_name, email, phone, company, job_title,
                created_by, created_at::text AS created_at
           FROM crm_contacts
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(contact_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "contact not found"),
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "contact query failed");
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(contact_json(&row)).into_response()
}

async fn create_contact(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateContactInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.contacts.create").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let first_name = input.first_name.trim();
    let last_name = input.last_name.trim();
    let email = input.email.trim();
    let phone = input.phone.as_deref().map(str::trim);
    let company = input.company.as_deref().map(str::trim);
    let job_title = input.job_title.as_deref().map(str::trim);
    if !valid_text(first_name, 100)
        || last_name.len() > 100
        || !valid_text(email, 320)
        || phone.is_some_and(|value| value.len() > 40)
        || company.is_some_and(|value| value.len() > 180)
        || job_title.is_some_and(|value| value.len() > 120)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "contact fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.contacts.create") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO crm_contacts
            (id, tenant_id, first_name, last_name, email, phone, company, job_title, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, first_name, last_name, email, phone, company, job_title,
                   created_by, created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(first_name)
    .bind(last_name)
    .bind(email)
    .bind(phone)
    .bind(company)
    .bind(job_title)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(db_error_status(&error), "contact could not be created");
        }
    };
    let body = contact_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "crm.contact.created",
        "crm_contact",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "crm.contact.created",
            "crm_contact",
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
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn list_opportunities(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.opportunities.read").await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.opportunities.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, name, description, estimated_value::text AS estimated_value,
                probability, expected_close_date::text AS expected_close_date, stage,
                created_by, created_at::text AS created_at
           FROM crm_opportunities
          WHERE tenant_id = $1
          ORDER BY expected_close_date, created_at DESC, id
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "opportunity query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(opportunity_json).collect())).into_response()
}

async fn get_opportunity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(opportunity_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.opportunities.read").await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.opportunities.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, name, description, estimated_value::text AS estimated_value,
                probability, expected_close_date::text AS expected_close_date, stage,
                created_by, created_at::text AS created_at
           FROM crm_opportunities
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(opportunity_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "opportunity not found");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "opportunity query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(opportunity_json(&row)).into_response()
}

async fn create_opportunity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateOpportunityInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal =
        match domain::require_principal(&headers, &pool, "crm.opportunities.create").await {
            Ok(value) => value,
            Err(response) => return response,
        };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = input.name.trim();
    let description = input.description.as_deref().map(str::trim);
    let estimated_value = input.estimated_value.trim();
    let expected_close_date = input.expected_close_date.trim();
    let stage = input.stage.trim().to_ascii_uppercase();
    if !valid_text(name, 180)
        || description.is_some_and(|value| value.chars().count() > 1000)
        || !positive_decimal(estimated_value)
        || !(0..=100).contains(&input.probability)
        || !valid_date_shape(expected_close_date)
        || !valid_opportunity_stage(&stage)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "opportunity fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.opportunities.create") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO crm_opportunities
            (id, tenant_id, name, description, estimated_value, probability,
             expected_close_date, stage, created_by)
         VALUES ($1, $2, $3, $4, $5::numeric, $6, $7::date, $8, $9)
         RETURNING id, name, description, estimated_value::text AS estimated_value,
                   probability, expected_close_date::text AS expected_close_date, stage,
                   created_by, created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(name)
    .bind(description)
    .bind(estimated_value)
    .bind(input.probability)
    .bind(expected_close_date)
    .bind(&stage)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(
                db_error_status(&error),
                "opportunity could not be created",
            );
        }
    };
    let body = opportunity_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "crm.opportunity.created",
        "crm_opportunity",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "crm.opportunity.created",
            "crm_opportunity",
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
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn list_campaigns(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.campaigns.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.campaigns.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let rows = match sqlx::query(
        "SELECT id, name, description, start_date::text AS start_date,
                end_date::text AS end_date, budget::text AS budget, status,
                created_by, created_at::text AS created_at
           FROM crm_campaigns
          WHERE tenant_id = $1
          ORDER BY start_date DESC, created_at DESC, id
          LIMIT 500",
    )
    .bind(principal.tenant_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "campaign query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(Value::Array(rows.iter().map(campaign_json).collect())).into_response()
}

async fn get_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(campaign_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.campaigns.read").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.campaigns.read") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let row = match sqlx::query(
        "SELECT id, name, description, start_date::text AS start_date,
                end_date::text AS end_date, budget::text AS budget, status,
                created_by, created_at::text AS created_at
           FROM crm_campaigns
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant_id)
    .bind(campaign_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "campaign not found"),
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "campaign query failed",
            );
        }
    };
    if tx.rollback().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    Json(campaign_json(&row)).into_response()
}

async fn create_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateCampaignInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::require_principal(&headers, &pool, "crm.campaigns.create").await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let idem = match domain::require_idempotency_key(&headers, "Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = input.name.trim();
    let description = input.description.as_deref().map(str::trim);
    let start_date = input.start_date.trim();
    let end_date = input.end_date.trim();
    let budget = input.budget.trim();
    if !valid_text(name, 180)
        || description.is_some_and(|value| value.chars().count() > 1000)
        || !valid_date_shape(start_date)
        || !valid_date_shape(end_date)
        || end_date < start_date
        || !nonnegative_decimal(budget)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "campaign fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, "crm.campaigns.create") {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO crm_campaigns
            (id, tenant_id, name, description, start_date, end_date, budget, created_by)
         VALUES ($1, $2, $3, $4, $5::date, $6::date, $7::numeric, $8)
         RETURNING id, name, description, start_date::text AS start_date,
                   end_date::text AS end_date, budget::text AS budget, status,
                   created_by, created_at::text AS created_at",
    )
    .bind(id)
    .bind(principal.tenant_id)
    .bind(name)
    .bind(description)
    .bind(start_date)
    .bind(end_date)
    .bind(budget)
    .bind(principal.user_id)
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Ok(row) => row,
        Err(error) => {
            return domain::error_response(
                db_error_status(&error),
                "campaign could not be created",
            );
        }
    };
    let body = campaign_json(&row);
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "crm.campaign.created",
        "crm_campaign",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || enqueue_outbox(
            &mut tx,
            principal.tenant_id,
            "crm.campaign.created",
            "crm_campaign",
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
            "audit/outbox/idempotency write failed",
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
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{Router, http::Method};

    #[test]
    fn validates_dates_decimal_precision_and_stages() {
        assert!(valid_date_shape("2026-12-30"));
        assert!(!valid_date_shape("30-12-2026"));
        assert!(!valid_date_shape("2026-12-3"));
        assert!(valid_opportunity_stage("NEGOTIATION"));
        assert!(!valid_opportunity_stage("DRAFT"));
        assert!(positive_decimal("1200.5000"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("1e3"));
        assert!(nonnegative_decimal("0"));
        assert!(!nonnegative_decimal("-1"));
    }

    #[tokio::test]
    async fn crm_routes_are_idempotent_scoped_and_audited() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "crm",
            &[
                "crm.leads.read",
                "crm.leads.create",
                "crm.contacts.read",
                "crm.contacts.create",
                "crm.opportunities.read",
                "crm.opportunities.create",
                "crm.campaigns.read",
                "crm.campaigns.create",
            ],
        )
        .await;
        let denied = seed_identity(&admin, "crm-denied", &["crm.leads.read"]).await;
        let foreign = seed_identity(&admin, "crm-foreign", &["crm.leads.read"]).await;
        let tenant = identity.tenant;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        crate::auth::test_select_issuer(&identity.issuer).await;
        let lead_payload = json!({
            "first_name": "Ada",
            "last_name": "Lovelace",
            "email": "ada@example.test",
            "phone": null,
            "company": "Analytical Engines",
            "source": "referral"
        });
        let lead_key = format!("crm-lead-key-{}", Uuid::new_v4());
        let (status, created_lead) = send_json(
            &app,
            Method::POST,
            "/crm/leads",
            &identity.token,
            Some(&lead_key),
            Some(lead_payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created_lead}");
        assert_eq!(created_lead["status"], "NEW");
        let lead_id = created_lead["id"].as_str().expect("lead id");

        let (replay_status, replay_body) = send_json(
            &app,
            Method::POST,
            "/crm/leads",
            &identity.token,
            Some(&lead_key),
            Some(lead_payload),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replay_body, created_lead);

        let (list_status, listed) =
            send_json(&app, Method::GET, "/crm/leads", &identity.token, None, None).await;
        assert_eq!(list_status, StatusCode::OK);
        assert_eq!(listed.as_array().map(Vec::len), Some(1));

        let (contact_status, contact) = send_json(
            &app,
            Method::POST,
            "/crm/contacts",
            &identity.token,
            Some(&format!("crm-contact-key-{}", Uuid::new_v4())),
            Some(json!({
                "first_name": "Grace",
                "last_name": "Hopper",
                "email": "grace@example.test",
                "phone": null,
                "company": "Navy",
                "job_title": "Rear Admiral"
            })),
        )
        .await;
        assert_eq!(contact_status, StatusCode::CREATED, "{contact}");

        let (opportunity_status, opportunity) = send_json(
            &app,
            Method::POST,
            "/crm/opportunities",
            &identity.token,
            Some(&format!("crm-opportunity-key-{}", Uuid::new_v4())),
            Some(json!({
                "name": "Compiler rollout",
                "description": "Annual license",
                "estimated_value": "12500.5000",
                "probability": 40,
                "expected_close_date": "2027-03-31",
                "stage": "proposal"
            })),
        )
        .await;
        assert_eq!(opportunity_status, StatusCode::CREATED, "{opportunity}");
        assert_eq!(opportunity["stage"], "PROPOSAL");
        assert_eq!(opportunity["estimated_value"], "12500.5000");

        let (campaign_status, campaign) = send_json(
            &app,
            Method::POST,
            "/crm/campaigns",
            &identity.token,
            Some(&format!("crm-campaign-key-{}", Uuid::new_v4())),
            Some(json!({
                "name": "Spring launch",
                "description": null,
                "start_date": "2027-03-01",
                "end_date": "2027-03-31",
                "budget": "1500.2500"
            })),
        )
        .await;
        assert_eq!(campaign_status, StatusCode::CREATED, "{campaign}");
        assert_eq!(campaign["status"], "DRAFT");

        let (bad_status, _) = send_json(
            &app,
            Method::POST,
            "/crm/opportunities",
            &identity.token,
            Some(&format!("crm-bad-key-{}", Uuid::new_v4())),
            Some(json!({
                "name": "Invalid",
                "estimated_value": "1e3",
                "probability": 10,
                "expected_close_date": "2027-03-31"
            })),
        )
        .await;
        assert_eq!(bad_status, StatusCode::BAD_REQUEST);

        crate::auth::test_select_issuer(&denied.issuer).await;
        let (denied_status, denied_body) = send_json(
            &app,
            Method::POST,
            "/crm/leads",
            &denied.token,
            Some("crm-denied-key-0001"),
            Some(json!({
                "first_name": "Denied",
                "last_name": "User",
                "email": "denied@example.test"
            })),
        )
        .await;
        assert_eq!(denied_status, StatusCode::FORBIDDEN);
        assert_eq!(denied_body["detail"], "permission denied");

        crate::auth::test_select_issuer(&foreign.issuer).await;
        let (foreign_status, _) = send_json(
            &app,
            Method::GET,
            &format!("/crm/leads/{lead_id}"),
            &foreign.token,
            None,
            None,
        )
        .await;
        assert_eq!(foreign_status, StatusCode::NOT_FOUND);

        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM integration_outbox
              WHERE tenant_id = $1 AND event_type LIKE 'crm.%'",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count crm outbox events");
        assert_eq!(outbox_count, 4);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
              WHERE tenant_id = $1 AND action LIKE 'crm.%'",
        )
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("count crm audit events");
        assert_eq!(audit_count, 4);

        identity.finish().await;
        denied.finish().await;
        foreign.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

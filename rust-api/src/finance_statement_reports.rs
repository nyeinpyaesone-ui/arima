use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{AppState, domain};

#[derive(Debug, Deserialize)]
struct StatementQuery {
    from_date: Option<String>,
    as_of: Option<String>,
}

async fn authorized<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
) -> Result<(Uuid, Uuid, sqlx::Transaction<'a, sqlx::Postgres>), StatusCode> {
    let principal = domain::authorize(headers, pool, "accounting.journals.read").await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, principal.tenant_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let checked =
        domain::authorize_in_transaction(headers, &mut tx, "accounting.journals.read").await?;
    Ok((checked.tenant_id, checked.user_id, tx))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/accounting/reports/income-statement",
            get(income_statement),
        )
        .route("/accounting/reports/balance-sheet", get(balance_sheet))
        .route(
            "/accounting/accounts/{account_id}/activity",
            get(account_activity),
        )
}

async fn income_statement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StatementQuery>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let (tenant_id, _, mut tx) = match authorized(&pool, &headers).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization or database failure"),
    };
    let range_valid = sqlx::query_scalar::<_, bool>(
        "SELECT COALESCE($1::date,date_trunc('year',CURRENT_DATE)::date) <= COALESCE($2::date,CURRENT_DATE)"
    ).bind(query.from_date.as_deref()).bind(query.as_of.as_deref())
    .fetch_one(&pool).await;
    if !matches!(range_valid, Ok(true)) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "date range is invalid or from_date is after as_of",
        );
    }
    let rows = sqlx::query(
        "SELECT a.account_type,a.code,a.name,a.normal_balance,j.currency, \
         COALESCE(SUM(CASE WHEN a.normal_balance='DEBIT' THEN l.debit-l.credit ELSE l.credit-l.debit END),0)::text AS net_activity \
         FROM accounts a JOIN journal_lines l ON l.tenant_id=a.tenant_id AND l.account_id=a.id \
         JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         WHERE a.tenant_id=$1 AND a.account_type IN ('REVENUE','EXPENSE') AND j.status='POSTED' \
           AND j.effective_date BETWEEN COALESCE($2::date,date_trunc('year',CURRENT_DATE)::date) AND COALESCE($3::date,CURRENT_DATE) \
         GROUP BY a.account_type,a.code,a.name,a.normal_balance,j.currency ORDER BY j.currency,a.account_type,a.code"
    )
    .bind(tenant_id)
    .bind(query.from_date.as_deref())
    .bind(query.as_of.as_deref())
    .fetch_all(&mut *tx)
    .await;
    let rows = match rows {
        Ok(value) => value,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "date filters must use YYYY-MM-DD",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "income statement query failed",
            );
        }
    };
    let details: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "account_type": row.get::<String,_>("account_type"),
                "code": row.get::<String,_>("code"),
                "name": row.get::<String,_>("name"),
                "currency": row.get::<String,_>("currency"),
                "net_activity": row.get::<String,_>("net_activity")
            })
        })
        .collect();
    let summaries = match sqlx::query(
        "SELECT j.currency, \
         COALESCE(SUM(l.credit-l.debit) FILTER (WHERE a.account_type='REVENUE'),0)::text AS revenue, \
         COALESCE(SUM(l.debit-l.credit) FILTER (WHERE a.account_type='EXPENSE'),0)::text AS expenses, \
         (COALESCE(SUM(l.credit-l.debit) FILTER (WHERE a.account_type='REVENUE'),0) - \
          COALESCE(SUM(l.debit-l.credit) FILTER (WHERE a.account_type='EXPENSE'),0))::text AS net_income \
         FROM journal_lines l JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         JOIN accounts a ON a.tenant_id=l.tenant_id AND a.id=l.account_id \
         WHERE l.tenant_id=$1 AND j.status='POSTED' AND a.account_type IN ('REVENUE','EXPENSE') \
           AND j.effective_date BETWEEN COALESCE($2::date,date_trunc('year',CURRENT_DATE)::date) AND COALESCE($3::date,CURRENT_DATE) \
         GROUP BY j.currency ORDER BY j.currency"
    )
    .bind(tenant_id)
    .bind(query.from_date.as_deref())
    .bind(query.as_of.as_deref())
    .fetch_all(&mut *tx)
    .await {
        Ok(value) => value.iter().map(|row| json!({
            "currency": row.get::<String,_>("currency"),
            "revenue": row.get::<String,_>("revenue"),
            "expenses": row.get::<String,_>("expenses"),
            "net_income": row.get::<String,_>("net_income")
        })).collect::<Vec<Value>>(),
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(StatusCode::BAD_REQUEST, "date filters must use YYYY-MM-DD");
        }
        Err(_) => return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "income statement totals failed"),
    };
    let from_date = match sqlx::query_scalar::<_, String>(
        "SELECT COALESCE($1::date,date_trunc('year',CURRENT_DATE)::date)::text",
    )
    .bind(query.from_date.as_deref())
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(_) => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "from_date must use YYYY-MM-DD",
            );
        }
    };
    let as_of =
        match sqlx::query_scalar::<_, String>("SELECT COALESCE($1::date,CURRENT_DATE)::text")
            .bind(query.as_of.as_deref())
            .fetch_one(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "as_of must use YYYY-MM-DD",
                );
            }
        };
    Json(json!({
        "from_date": from_date,
        "as_of": as_of,
        "basis": "POSTED_GENERAL_LEDGER_ACTIVITY",
        "accounts": details,
        "totals_by_currency": summaries
    }))
    .into_response()
}

async fn balance_sheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StatementQuery>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let (tenant_id, _, mut tx) = match authorized(&pool, &headers).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization or database failure"),
    };
    let rows = sqlx::query(
        "SELECT a.account_type,a.code,a.name,a.normal_balance,j.currency, \
         SUM(CASE WHEN a.normal_balance='DEBIT' THEN l.debit-l.credit ELSE l.credit-l.debit END)::text AS balance \
         FROM accounts a JOIN journal_lines l ON l.tenant_id=a.tenant_id AND l.account_id=a.id \
         JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         WHERE a.tenant_id=$1 AND a.account_type IN ('ASSET','LIABILITY','EQUITY') \
           AND j.status='POSTED' AND j.effective_date <= COALESCE($2::date,CURRENT_DATE) \
         GROUP BY a.account_type,a.code,a.name,a.normal_balance,j.currency ORDER BY j.currency,a.account_type,a.code"
    )
    .bind(tenant_id).bind(query.as_of.as_deref()).fetch_all(&mut *tx).await;
    let rows = match rows {
        Ok(value) => value,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(StatusCode::BAD_REQUEST, "as_of must use YYYY-MM-DD");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "balance sheet query failed",
            );
        }
    };
    let accounts: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "account_type": row.get::<String,_>("account_type"),
                "code": row.get::<String,_>("code"),
                "name": row.get::<String,_>("name"),
                "currency": row.get::<String,_>("currency"),
                "balance": row.get::<String,_>("balance")
            })
        })
        .collect();
    let totals = sqlx::query(
        "SELECT j.currency, \
         COALESCE(SUM(CASE WHEN a.account_type='ASSET' THEN CASE WHEN a.normal_balance='DEBIT' THEN l.debit-l.credit ELSE l.credit-l.debit END END),0)::text AS assets, \
         COALESCE(SUM(CASE WHEN a.account_type='LIABILITY' THEN CASE WHEN a.normal_balance='DEBIT' THEN l.debit-l.credit ELSE l.credit-l.debit END END),0)::text AS liabilities, \
         COALESCE(SUM(CASE WHEN a.account_type='EQUITY' THEN CASE WHEN a.normal_balance='DEBIT' THEN l.debit-l.credit ELSE l.credit-l.debit END END),0)::text AS equity \
         FROM journal_lines l JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         JOIN accounts a ON a.tenant_id=l.tenant_id AND a.id=l.account_id \
         WHERE l.tenant_id=$1 AND j.status='POSTED' AND j.effective_date <= COALESCE($2::date,CURRENT_DATE) \
           AND a.account_type IN ('ASSET','LIABILITY','EQUITY') GROUP BY j.currency ORDER BY j.currency"
    )
    .bind(tenant_id).bind(query.as_of.as_deref()).fetch_all(&mut *tx).await;
    let totals = match totals {
        Ok(value) => value,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "balance sheet totals failed",
            );
        }
    };
    let summary: Vec<Value> = totals
        .iter()
        .map(|row| {
            json!({
                "currency": row.get::<String,_>("currency"),
                "assets": row.get::<String,_>("assets"),
                "liabilities": row.get::<String,_>("liabilities"),
                "equity": row.get::<String,_>("equity")
            })
        })
        .collect();
    let as_of =
        match sqlx::query_scalar::<_, String>("SELECT COALESCE($1::date,CURRENT_DATE)::text")
            .bind(query.as_of.as_deref())
            .fetch_one(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::BAD_REQUEST,
                    "as_of must use YYYY-MM-DD",
                );
            }
        };
    Json(json!({
        "as_of": as_of,
        "basis": "POSTED_GENERAL_LEDGER_BALANCES_PRE_CLOSING",
        "accounts": accounts,
        "totals_by_currency": summary,
        "note": "Revenue and expense accounts are not closed into retained earnings by this report."
    }))
    .into_response()
}

async fn account_activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(account_id): Path<Uuid>,
    Query(query): Query<StatementQuery>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let (tenant_id, _, mut tx) = match authorized(&pool, &headers).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization or database failure"),
    };
    let account = sqlx::query(
        "SELECT id,code,name,account_type,normal_balance FROM accounts WHERE tenant_id=$1 AND id=$2"
    ).bind(tenant_id).bind(account_id).fetch_optional(&mut *tx).await;
    let account = match account {
        Ok(Some(value)) => value,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "account not found"),
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "account lookup failed",
            );
        }
    };
    let rows = sqlx::query(
        "SELECT j.id AS journal_id,j.journal_number,j.effective_date::text AS effective_date,j.currency, \
         l.line_number,l.description,l.debit::text AS debit,l.credit::text AS credit \
         FROM journal_lines l JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         WHERE l.tenant_id=$1 AND l.account_id=$2 AND j.status='POSTED' \
           AND j.effective_date BETWEEN COALESCE($3::date,'0001-01-01'::date) AND COALESCE($4::date,CURRENT_DATE) \
         ORDER BY j.effective_date,j.journal_number,l.line_number"
    ).bind(tenant_id).bind(account_id).bind(query.from_date.as_deref()).bind(query.as_of.as_deref())
    .fetch_all(&mut *tx).await;
    let rows = match rows {
        Ok(value) => value,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "date filters must use YYYY-MM-DD",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "account activity query failed",
            );
        }
    };
    let entries: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "journal_id": row.get::<Uuid,_>("journal_id"),
                "journal_number": row.get::<String,_>("journal_number"),
                "effective_date": row.get::<String,_>("effective_date"),
                "currency": row.get::<String,_>("currency"),
                "line_number": row.get::<i32,_>("line_number"),
                "description": row.get::<String,_>("description"),
                "debit": row.get::<String,_>("debit"),
                "credit": row.get::<String,_>("credit")
            })
        })
        .collect();
    Json(json!({
        "account": {
            "id": account.get::<Uuid,_>("id"),
            "code": account.get::<String,_>("code"),
            "name": account.get::<String,_>("name"),
            "account_type": account.get::<String,_>("account_type"),
            "normal_balance": account.get::<String,_>("normal_balance")
        },
        "from_date": query.from_date,
        "as_of": query.as_of,
        "entries": entries,
        "entry_count": entries.len()
    }))
    .into_response()
}

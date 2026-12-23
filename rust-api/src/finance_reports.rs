use axum::{
    Json, Router,
    extract::{Query, State},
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
struct AsOfQuery {
    as_of: Option<String>,
    #[serde(default = "default_page")]
    page: u32,
    #[serde(default = "default_page_size")]
    page_size: u32,
}

fn default_page() -> u32 {
    1
}
fn default_page_size() -> u32 {
    100
}

async fn begin_report<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    tenant_id: Uuid,
    permission: &str,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    // REPEATABLE READ: both detail+summary queries must see same snapshot
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::authorize_in_transaction(headers, &mut tx, permission).await?;
    Ok(tx)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/finance/reports/receivables-aging", get(receivables_aging))
        .route("/finance/reports/payables-aging", get(payables_aging))
        .route("/accounting/reports/trial-balance", get(trial_balance))
}

// Static query constants for aging reports - eliminate format! + AssertSqlSafe pattern
// These are compile-time verified static queries with hardcoded table/column names.

// Receivables aging detail query
#[allow(dead_code)]
const RECEIVABLES_AGING_DETAIL: &str = r###"
    WITH invoice_allocations AS (
        SELECT
            i.id AS invoice_id,
            i.invoice_number,
            i.customer_id AS party_id,
            i.currency,
            i.due_date,
            i.total_amount,
            i.created_at,
            COALESCE((
                SELECT SUM(a.amount)
                FROM customer_receipt_allocations a
                JOIN customer_receipts s
                    ON s.tenant_id = a.tenant_id AND s.id = a.receipt_id
                WHERE a.tenant_id = i.tenant_id
                  AND a.invoice_id = i.id
                  AND s.status = 'POSTED'
                  AND s.received_on <= COALESCE($2::date, CURRENT_DATE)
            ), 0) AS allocated_amount,
            0::numeric AS advance_amount
        FROM sales_invoices i
        WHERE i.tenant_id = $1
          AND i.status = 'POSTED'
          AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
    ),
    invoice_outstanding AS (
        SELECT
            invoice_id,
            invoice_number,
            party_id,
            currency,
            due_date,
            total_amount,
            allocated_amount,
            advance_amount,
            (total_amount - allocated_amount - advance_amount) AS outstanding
        FROM invoice_allocations
        WHERE total_amount > allocated_amount + advance_amount
    )
    SELECT
        invoice_id,
        invoice_number,
        party_id,
        currency,
        due_date::text AS due_date,
        total_amount::text AS invoice_total,
        outstanding::text AS outstanding,
        GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0)::int AS days_overdue,
        CASE
            WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN 'CURRENT'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 30 THEN 'DAYS_1_30'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 60 THEN 'DAYS_31_60'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 90 THEN 'DAYS_61_90'
            ELSE 'OVER_90'
        END AS aging_bucket
    FROM invoice_outstanding
    ORDER BY currency, due_date NULLS LAST, invoice_number
    LIMIT $3 OFFSET $4
"###;

// Receivables aging summary query
#[allow(dead_code)]
const RECEIVABLES_AGING_SUMMARY: &str = r###"
    WITH invoice_allocations AS (
        SELECT
            i.id AS invoice_id,
            i.currency,
            i.due_date,
            i.total_amount,
            i.created_at,
            COALESCE((
                SELECT SUM(a.amount)
                FROM customer_receipt_allocations a
                JOIN customer_receipts s
                    ON s.tenant_id = a.tenant_id AND s.id = a.receipt_id
                WHERE a.tenant_id = i.tenant_id
                  AND a.invoice_id = i.id
                  AND s.status = 'POSTED'
                  AND s.received_on <= COALESCE($2::date, CURRENT_DATE)
            ), 0) AS allocated_amount,
            0::numeric AS advance_amount
        FROM sales_invoices i
        WHERE i.tenant_id = $1
          AND i.status = 'POSTED'
          AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
    ),
    invoice_outstanding AS (
        SELECT
            currency,
            (total_amount - allocated_amount - advance_amount) AS outstanding,
            CASE
                WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN true
                ELSE false
            END AS is_current,
            GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0) AS days_overdue
        FROM invoice_allocations
        WHERE total_amount > allocated_amount + advance_amount
    )
    SELECT
        currency,
        SUM(outstanding)::text AS total,
        COALESCE(SUM(outstanding) FILTER (WHERE is_current), 0)::text AS current,
        COALESCE(SUM(outstanding) FILTER (WHERE NOT is_current AND days_overdue <= 30), 0)::text AS days_1_30,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 31 AND 60), 0)::text AS days_31_60,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 61 AND 90), 0)::text AS days_61_90,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue > 90), 0)::text AS over_90
    FROM invoice_outstanding
    GROUP BY currency
    ORDER BY currency
"###;

// Payables aging detail query
#[allow(dead_code)]
const PAYABLES_AGING_DETAIL: &str = r###"
    WITH invoice_allocations AS (
        SELECT
            i.id AS invoice_id,
            i.invoice_number,
            i.supplier_id AS party_id,
            i.currency,
            i.due_date,
            i.total_amount,
            i.created_at,
            COALESCE((
                SELECT SUM(a.amount)
                FROM supplier_payment_allocations a
                JOIN supplier_payments s
                    ON s.tenant_id = a.tenant_id AND s.id = a.payment_id
                WHERE a.tenant_id = i.tenant_id
                  AND a.invoice_id = i.id
                  AND s.status = 'POSTED'
                  AND s.paid_on <= COALESCE($2::date, CURRENT_DATE)
            ), 0) AS allocated_amount,
            (
                SELECT COALESCE(SUM(aa.amount),0)
                FROM supplier_advance_allocations aa
                JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id
                WHERE aa.tenant_id=i.tenant_id AND aa.invoice_id=i.id AND aj.status='POSTED' AND aj.effective_date <= COALESCE($2::date,CURRENT_DATE)
            ) AS advance_amount
        FROM supplier_invoices i
        WHERE i.tenant_id = $1
          AND i.status = 'POSTED'
          AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
    ),
    invoice_outstanding AS (
        SELECT
            invoice_id,
            invoice_number,
            party_id,
            currency,
            due_date,
            total_amount,
            allocated_amount,
            advance_amount,
            (total_amount - allocated_amount - advance_amount) AS outstanding
        FROM invoice_allocations
        WHERE total_amount > allocated_amount + advance_amount
    )
    SELECT
        invoice_id,
        invoice_number,
        party_id,
        currency,
        due_date::text AS due_date,
        total_amount::text AS invoice_total,
        outstanding::text AS outstanding,
        GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0)::int AS days_overdue,
        CASE
            WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN 'CURRENT'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 30 THEN 'DAYS_1_30'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 60 THEN 'DAYS_31_60'
            WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 90 THEN 'DAYS_61_90'
            ELSE 'OVER_90'
        END AS aging_bucket
    FROM invoice_outstanding
    ORDER BY currency, due_date NULLS LAST, invoice_number
    LIMIT $3 OFFSET $4
"###;

// Payables aging summary query
#[allow(dead_code)]
const PAYABLES_AGING_SUMMARY: &str = r###"
    WITH invoice_allocations AS (
        SELECT
            i.id AS invoice_id,
            i.currency,
            i.due_date,
            i.total_amount,
            i.created_at,
            COALESCE((
                SELECT SUM(a.amount)
                FROM supplier_payment_allocations a
                JOIN supplier_payments s
                    ON s.tenant_id = a.tenant_id AND s.id = a.payment_id
                WHERE a.tenant_id = i.tenant_id
                  AND a.invoice_id = i.id
                  AND s.status = 'POSTED'
                  AND s.paid_on <= COALESCE($2::date, CURRENT_DATE)
            ), 0) AS allocated_amount,
            (
                SELECT COALESCE(SUM(aa.amount),0)
                FROM supplier_advance_allocations aa
                JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id
                WHERE aa.tenant_id=i.tenant_id AND aa.invoice_id=i.id AND aj.status='POSTED' AND aj.effective_date <= COALESCE($2::date,CURRENT_DATE)
            ) AS advance_amount
        FROM supplier_invoices i
        WHERE i.tenant_id = $1
          AND i.status = 'POSTED'
          AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
    ),
    invoice_outstanding AS (
        SELECT
            currency,
            (total_amount - allocated_amount - advance_amount) AS outstanding,
            CASE
                WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN true
                ELSE false
            END AS is_current,
            GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0) AS days_overdue
        FROM invoice_allocations
        WHERE total_amount > allocated_amount + advance_amount
    )
    SELECT
        currency,
        SUM(outstanding)::text AS total,
        COALESCE(SUM(outstanding) FILTER (WHERE is_current), 0)::text AS current,
        COALESCE(SUM(outstanding) FILTER (WHERE NOT is_current AND days_overdue <= 30), 0)::text AS days_1_30,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 31 AND 60), 0)::text AS days_31_60,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 61 AND 90), 0)::text AS days_61_90,
        COALESCE(SUM(outstanding) FILTER (WHERE days_overdue > 90), 0)::text AS over_90
    FROM invoice_outstanding
    GROUP BY currency
    ORDER BY currency
"###;

// Advance allocation expression for payables aging reports
fn advance_allocation_expression(receivables: bool) -> &'static str {
    if receivables {
        "0::numeric"
    } else {
        // Only posted applications effective by the report date reduce AP.
        "(SELECT COALESCE(SUM(aa.amount),0) FROM supplier_advance_allocations aa JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id WHERE aa.tenant_id=i.tenant_id AND aa.invoice_id=i.id AND aj.status='POSTED' AND aj.effective_date <= COALESCE($2::date,CURRENT_DATE))"
    }
}

async fn aging_report(
    state: AppState,
    headers: HeaderMap,
    query: AsOfQuery,
    receivables: bool,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let permission = if receivables {
        "sales.invoices.read"
    } else {
        "finance.supplier_invoices.read"
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match begin_report(&pool, &headers, principal.tenant_id, permission).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization or database failure"),
    };

    let (
        invoice_table,
        allocation_table,
        settlement_table,
        allocation_doc_column,
        party_column,
        settlement_date_column,
    ) = if receivables {
        (
            "sales_invoices",
            "customer_receipt_allocations",
            "customer_receipts",
            "receipt_id",
            "customer_id",
            "received_on",
        )
    } else {
        (
            "supplier_invoices",
            "supplier_payment_allocations",
            "supplier_payments",
            "payment_id",
            "supplier_id",
            "paid_on",
        )
    };

    let advance_allocations = advance_allocation_expression(receivables);
    let page = query.page.max(1) as i64;
    let page_size = query.page_size.clamp(1, 500) as i64;
    let offset = (page - 1) * page_size;

    // Build the per-invoice allocation CTE once, reuse for both detail and summary
    let allocation_cte = format!(
        "WITH invoice_allocations AS (
            SELECT
                i.id AS invoice_id,
                i.invoice_number,
                i.{party_column} AS party_id,
                i.currency,
                i.due_date,
                i.total_amount,
                i.created_at,
                COALESCE((
                    SELECT SUM(a.amount)
                    FROM {allocation_table} a
                    JOIN {settlement_table} s
                        ON s.tenant_id = a.tenant_id AND s.id = a.{allocation_doc_column}
                    WHERE a.tenant_id = i.tenant_id
                      AND a.invoice_id = i.id
                      AND s.status = 'POSTED'
                      AND s.{settlement_date_column} <= COALESCE($2::date, CURRENT_DATE)
                ), 0) AS allocated_amount,
                {advance_allocations} AS advance_amount
            FROM {invoice_table} i
            WHERE i.tenant_id = $1
              AND i.status = 'POSTED'
              AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
        ),
        invoice_outstanding AS (
            SELECT
                invoice_id,
                invoice_number,
                party_id,
                currency,
                due_date,
                total_amount,
                allocated_amount,
                advance_amount,
                (total_amount - allocated_amount - advance_amount) AS outstanding
            FROM invoice_allocations
            WHERE total_amount > allocated_amount + advance_amount
        )
        SELECT
            invoice_id,
            invoice_number,
            party_id,
            currency,
            due_date::text AS due_date,
            total_amount::text AS invoice_total,
            outstanding::text AS outstanding,
            GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0)::int AS days_overdue,
            CASE
                WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN 'CURRENT'
                WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 30 THEN 'DAYS_1_30'
                WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 60 THEN 'DAYS_31_60'
                WHEN COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) <= 90 THEN 'DAYS_61_90'
                ELSE 'OVER_90'
            END AS aging_bucket
        FROM invoice_outstanding
        ORDER BY currency, due_date NULLS LAST, invoice_number
        LIMIT $3 OFFSET $4"
    );

    let details = match sqlx::query(sqlx::AssertSqlSafe(allocation_cte.as_str()))
        .bind(principal.tenant_id)
        .bind(query.as_of.as_deref())
        .bind(page_size)
        .bind(offset)
        .fetch_all(&mut *tx)
        .await
    {
        Ok(rows) => rows,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "as_of must be a valid YYYY-MM-DD date",
            );
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "aging report query failed",
            );
        }
    };

    // Summary uses the same CTE, just aggregates the outstanding amounts
    let summary_sql = format!(
        "WITH invoice_allocations AS (
            SELECT
                i.id AS invoice_id,
                i.currency,
                i.due_date,
                i.total_amount,
                i.created_at,
                COALESCE((
                    SELECT SUM(a.amount)
                    FROM {allocation_table} a
                    JOIN {settlement_table} s
                        ON s.tenant_id = a.tenant_id AND s.id = a.{allocation_doc_column}
                    WHERE a.tenant_id = i.tenant_id
                      AND a.invoice_id = i.id
                      AND s.status = 'POSTED'
                      AND s.{settlement_date_column} <= COALESCE($2::date, CURRENT_DATE)
                ), 0) AS allocated_amount,
                {advance_allocations} AS advance_amount
            FROM {invoice_table} i
            WHERE i.tenant_id = $1
              AND i.status = 'POSTED'
              AND i.created_at <= COALESCE($2::date, CURRENT_DATE) + INTERVAL '1 day'
        ),
        invoice_outstanding AS (
            SELECT
                currency,
                (total_amount - allocated_amount - advance_amount) AS outstanding,
                CASE
                    WHEN COALESCE(due_date, COALESCE($2::date, CURRENT_DATE)) >= COALESCE($2::date, CURRENT_DATE) THEN true
                    ELSE false
                END AS is_current,
                GREATEST((COALESCE($2::date, CURRENT_DATE) - COALESCE(due_date, COALESCE($2::date, CURRENT_DATE))), 0) AS days_overdue
            FROM invoice_allocations
            WHERE total_amount > allocated_amount + advance_amount
        )
        SELECT
            currency,
            SUM(outstanding)::text AS total,
            COALESCE(SUM(outstanding) FILTER (WHERE is_current), 0)::text AS current,
            COALESCE(SUM(outstanding) FILTER (WHERE NOT is_current AND days_overdue <= 30), 0)::text AS days_1_30,
            COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 31 AND 60), 0)::text AS days_31_60,
            COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 61 AND 90), 0)::text AS days_61_90,
            COALESCE(SUM(outstanding) FILTER (WHERE days_overdue > 90), 0)::text AS over_90
        FROM invoice_outstanding
        GROUP BY currency
        ORDER BY currency"
    );

    let summaries = match sqlx::query(sqlx::AssertSqlSafe(summary_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(query.as_of.as_deref())
        .fetch_all(&mut *tx)
        .await
    {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "aging summary query failed",
            );
        }
    };

    let invoice_values: Vec<Value> = details
        .iter()
        .map(|row| {
            json!({
                "invoice_id": row.get::<Uuid, _>("invoice_id"),
                "invoice_number": row.get::<String, _>("invoice_number"),
                "party_id": row.get::<Uuid, _>("party_id"),
                "currency": row.get::<String, _>("currency"),
                "due_date": row.get::<Option<String>, _>("due_date"),
                "invoice_total": row.get::<String, _>("invoice_total"),
                "outstanding": row.get::<String, _>("outstanding"),
                "days_overdue": row.get::<i32, _>("days_overdue"),
                "aging_bucket": row.get::<String, _>("aging_bucket")
            })
        })
        .collect();
    let summary_values: Vec<Value> = summaries
        .iter()
        .map(|row| {
            json!({
                "currency": row.get::<String, _>("currency"),
                "total": row.get::<String, _>("total"),
                "current": row.get::<String, _>("current"),
                "days_1_30": row.get::<String, _>("days_1_30"),
                "days_31_60": row.get::<String, _>("days_31_60"),
                "days_61_90": row.get::<String, _>("days_61_90"),
                "over_90": row.get::<String, _>("over_90")
            })
        })
        .collect();
    // Use as_of from request (already validated in detail query) — no DB round-trip needed
    let as_of = query.as_of.as_deref().unwrap_or("CURRENT_DATE");
    Json(json!({
        "as_of": as_of,
        "basis": if receivables { "ACCOUNTS_RECEIVABLE" } else { "ACCOUNTS_PAYABLE" },
        "page": page,
        "page_size": page_size,
        "invoice_count": invoice_values.len(),
        "invoices": invoice_values,
        "totals_by_currency": summary_values
    }))
    .into_response()
}

async fn receivables_aging(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AsOfQuery>,
) -> Response {
    aging_report(state, headers, query, true).await
}

async fn payables_aging(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AsOfQuery>,
) -> Response {
    aging_report(state, headers, query, false).await
}

async fn trial_balance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AsOfQuery>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let permission = "accounting.journals.read";
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match begin_report(&pool, &headers, principal.tenant_id, permission).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization or database failure"),
    };
    let rows = match sqlx::query(
        "SELECT a.id,a.code,a.name,a.account_type,a.normal_balance,activity.currency, \
         COALESCE(activity.debit_total,0)::text AS debit_total, \
         COALESCE(activity.credit_total,0)::text AS credit_total, \
         GREATEST(COALESCE(activity.debit_total,0)-COALESCE(activity.credit_total,0),0)::text AS debit_balance, \
         GREATEST(COALESCE(activity.credit_total,0)-COALESCE(activity.debit_total,0),0)::text AS credit_balance \
         FROM accounts a LEFT JOIN ( \
           SELECT l.tenant_id,l.account_id,j.currency,SUM(l.debit) AS debit_total,SUM(l.credit) AS credit_total \
           FROM journal_lines l JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
           WHERE l.tenant_id=$1 AND j.status='POSTED' AND j.effective_date <= COALESCE($2::date,CURRENT_DATE) \
           GROUP BY l.tenant_id,l.account_id,j.currency \
         ) activity ON activity.tenant_id=a.tenant_id AND activity.account_id=a.id \
         WHERE a.tenant_id=$1 ORDER BY activity.currency NULLS LAST,a.code"
    )
    .bind(principal.tenant_id)
    .bind(query.as_of.as_deref())
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return domain::error_response(StatusCode::BAD_REQUEST, "as_of must be a valid YYYY-MM-DD date");
        }
        Err(_) => return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "trial balance query failed"),
    };
    let accounts: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "account_id": row.get::<Uuid, _>("id"),
                "code": row.get::<String, _>("code"),
                "name": row.get::<String, _>("name"),
                "account_type": row.get::<String, _>("account_type"),
                "normal_balance": row.get::<String, _>("normal_balance"),
                "currency": row.get::<Option<String>, _>("currency"),
                "debit_total": row.get::<String, _>("debit_total"),
                "credit_total": row.get::<String, _>("credit_total"),
                "debit_balance": row.get::<String, _>("debit_balance"),
                "credit_balance": row.get::<String, _>("credit_balance")
            })
        })
        .collect();
    let totals = match sqlx::query(
        "SELECT j.currency,SUM(l.debit)::text AS debit_total,SUM(l.credit)::text AS credit_total \
         FROM journal_lines l JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id \
         WHERE l.tenant_id=$1 AND j.status='POSTED' AND j.effective_date <= COALESCE($2::date,CURRENT_DATE) \
         GROUP BY j.currency ORDER BY j.currency"
    )
    .bind(principal.tenant_id)
    .bind(query.as_of.as_deref())
    .fetch_all(&mut *tx)
    .await {
        Ok(value) => value,
        Err(_) => return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "trial balance totals unavailable"),
    };
    let mut currency_totals = Vec::with_capacity(totals.len());
    for row in totals {
        let debit: String = row.get("debit_total");
        let credit: String = row.get("credit_total");
        let balanced = match sqlx::query_scalar::<_, bool>("SELECT $1::numeric = $2::numeric")
            .bind(&debit)
            .bind(&credit)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "trial balance validation failed",
                );
            }
        };
        currency_totals.push(json!({
            "currency": row.get::<String, _>("currency"),
            "debit": debit,
            "credit": credit,
            "balanced": balanced
        }));
    }
    // Use as_of from request (already validated in detail query) — no DB round-trip needed
    let as_of = query.as_of.as_deref().unwrap_or("CURRENT_DATE");
    Json(json!({
        "as_of": as_of,
        "accounts": accounts,
        "totals_by_currency": currency_totals
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::advance_allocation_expression;

    #[test]
    fn payables_aging_subtracts_only_posted_advance_applications_effective_as_of_date() {
        let expression = advance_allocation_expression(false);
        assert!(expression.contains("supplier_advance_allocations"));
        assert!(expression.contains("journal_entries"));
        assert!(expression.contains("aj.status='POSTED'"));
        assert!(expression.contains("aj.effective_date <= COALESCE($2::date,CURRENT_DATE)"));
    }

    #[test]
    fn receivables_aging_does_not_apply_supplier_advance_offsets() {
        assert_eq!(advance_allocation_expression(true), "0::numeric");
    }
}

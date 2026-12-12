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
}

fn error(status: StatusCode, detail: &'static str) -> Response {
    (status, Json(json!({ "detail": detail }))).into_response()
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

fn aging_report_sql(receivables: bool) -> String {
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
    let advance_totals = if receivables {
        "SELECT NULL::uuid AS tenant_id, NULL::uuid AS invoice_id, 0::numeric AS amount WHERE false"
    } else {
        "SELECT aa.tenant_id, aa.invoice_id, SUM(aa.amount) AS amount
         FROM supplier_advance_allocations aa
         JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id
         WHERE aa.tenant_id=$1 AND aj.status='POSTED'
           AND aj.effective_date <= COALESCE($2::date,CURRENT_DATE)
         GROUP BY aa.tenant_id, aa.invoice_id"
    };

    format!(
        r#"WITH settlement_totals AS (
             SELECT a.tenant_id, a.invoice_id, SUM(a.amount) AS amount
             FROM {allocation_table} a
             JOIN {settlement_table} s
               ON s.tenant_id=a.tenant_id AND s.id=a.{allocation_doc_column}
             WHERE a.tenant_id=$1 AND s.status='POSTED'
               AND s.{settlement_date_column} <= COALESCE($2::date,CURRENT_DATE)
             GROUP BY a.tenant_id, a.invoice_id
           ),
           advance_totals AS ({advance_totals}),
           open_items AS (
             SELECT i.id, i.invoice_number, i.{party_column} AS party_id, i.currency,
                    i.due_date,
                    i.total_amount,
                    i.total_amount - COALESCE(st.amount,0) - COALESCE(at.amount,0) AS outstanding,
                    GREATEST(
                      COALESCE($2::date,CURRENT_DATE)
                      - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)),
                      0
                    )::int AS days_overdue,
                    (
                      COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE))
                      >= COALESCE($2::date,CURRENT_DATE)
                    ) AS is_current,
                    CASE
                      WHEN COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE))
                           >= COALESCE($2::date,CURRENT_DATE) THEN 'CURRENT'
                      WHEN COALESCE($2::date,CURRENT_DATE)
                           - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 30
                        THEN 'DAYS_1_30'
                      WHEN COALESCE($2::date,CURRENT_DATE)
                           - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 60
                        THEN 'DAYS_31_60'
                      WHEN COALESCE($2::date,CURRENT_DATE)
                           - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 90
                        THEN 'DAYS_61_90'
                      ELSE 'OVER_90'
                    END AS aging_bucket
             FROM {invoice_table} i
             LEFT JOIN settlement_totals st
               ON st.tenant_id=i.tenant_id AND st.invoice_id=i.id
             LEFT JOIN advance_totals at
               ON at.tenant_id=i.tenant_id AND at.invoice_id=i.id
             WHERE i.tenant_id=$1 AND i.status='POSTED'
               AND i.created_at < ((COALESCE($2::date,CURRENT_DATE) + 1)::timestamp AT TIME ZONE current_setting('TimeZone'))
               AND i.total_amount > COALESCE(st.amount,0) + COALESCE(at.amount,0)
           ),
           summary_rows AS (
             SELECT currency,
                    SUM(outstanding)::text AS total,
                    COALESCE(SUM(outstanding) FILTER (WHERE is_current),0)::text AS current_amount,
                    COALESCE(SUM(outstanding) FILTER (
                      WHERE NOT is_current AND days_overdue <= 30
                    ),0)::text AS days_1_30,
                    COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 31 AND 60),0)::text AS days_31_60,
                    COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 61 AND 90),0)::text AS days_61_90,
                    COALESCE(SUM(outstanding) FILTER (WHERE days_overdue > 90),0)::text AS over_90
             FROM open_items
             GROUP BY currency
           )
           SELECT
             COALESCE((
               SELECT jsonb_agg(
                 jsonb_build_object(
                   'invoice_id', id,
                   'invoice_number', invoice_number,
                   'party_id', party_id,
                   'currency', currency,
                   'due_date', due_date::text,
                   'invoice_total', total_amount::text,
                   'outstanding', outstanding::text,
                   'days_overdue', days_overdue,
                   'aging_bucket', aging_bucket
                 )
                 ORDER BY currency, due_date NULLS LAST, invoice_number
               )
               FROM open_items
             ), '[]'::jsonb) AS invoices,
             COALESCE((
               SELECT jsonb_agg(
                 jsonb_build_object(
                   'currency', currency,
                   'total', total,
                   'current', current_amount,
                   'days_1_30', days_1_30,
                   'days_31_60', days_31_60,
                   'days_61_90', days_61_90,
                   'over_90', over_90
                 )
                 ORDER BY currency
               )
               FROM summary_rows
             ), '[]'::jsonb) AS totals_by_currency,
             COALESCE($2::date,CURRENT_DATE)::text AS as_of"#
    )
}
async fn aging_report(
    state: AppState,
    headers: HeaderMap,
    query: AsOfQuery,
    receivables: bool,
) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let permission = if receivables {
        "sales.invoices.read"
    } else {
        "finance.supplier_invoices.read"
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let mut tx = match begin_report(&pool, &headers, principal.tenant_id, permission).await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization or database failure"),
    };

    let report_sql = aging_report_sql(receivables);
    let report = match sqlx::query(&report_sql)
        .bind(principal.tenant_id)
        .bind(query.as_of.as_deref())
        .fetch_one(&mut *tx)
        .await
    {
        Ok(row) => row,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("22007") => {
            return error(
                StatusCode::BAD_REQUEST,
                "as_of must be a valid YYYY-MM-DD date",
            );
        }
        Err(_) => return error(StatusCode::SERVICE_UNAVAILABLE, "aging report query failed"),
    };

    let invoice_values = report.get::<sqlx::types::Json<Value>, _>("invoices").0;
    let summary_values = report
        .get::<sqlx::types::Json<Value>, _>("totals_by_currency")
        .0;
    let invoice_count = invoice_values.as_array().map_or(0, |values| values.len());
    let as_of = report.get::<String, _>("as_of");
    Json(json!({
        "as_of": as_of,
        "basis": if receivables { "ACCOUNTS_RECEIVABLE" } else { "ACCOUNTS_PAYABLE" },
        "invoice_count": invoice_count,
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
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let permission = "accounting.journals.read";
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let mut tx = match begin_report(&pool, &headers, principal.tenant_id, permission).await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization or database failure"),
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
            return error(StatusCode::BAD_REQUEST, "as_of must be a valid YYYY-MM-DD date");
        }
        Err(_) => return error(StatusCode::SERVICE_UNAVAILABLE, "trial balance query failed"),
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
        Err(_) => return error(StatusCode::SERVICE_UNAVAILABLE, "trial balance totals unavailable"),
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
                return error(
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
    let as_of =
        match sqlx::query_scalar::<_, String>("SELECT COALESCE($1::date,CURRENT_DATE)::text")
            .bind(query.as_of.as_deref())
            .fetch_one(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "as_of must be a valid YYYY-MM-DD date",
                );
            }
        };
    Json(json!({
        "as_of": as_of,
        "accounts": accounts,
        "totals_by_currency": currency_totals
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::aging_report_sql;
    use uuid::Uuid;

    #[test]
    fn aging_report_aggregates_settlements_once_for_details_and_summary() {
        for receivables in [true, false] {
            let query = aging_report_sql(receivables);
            assert!(query.contains("WITH settlement_totals AS"));
            assert!(query.contains("open_items AS"));
            assert!(query.contains("summary_rows AS"));
            assert!(query.contains("i.created_at < ((COALESCE($2::date,CURRENT_DATE) + 1)::timestamp AT TIME ZONE current_setting('TimeZone'))"));
            assert!(!query.contains("i.created_at::date"));
            assert_eq!(
                query.matches("FROM customer_receipt_allocations").count(),
                if receivables { 1 } else { 0 }
            );
            assert_eq!(
                query.matches("FROM supplier_payment_allocations").count(),
                if receivables { 0 } else { 1 }
            );
            assert_eq!(query.matches("FROM open_items").count(), 2);
            assert!(!query.contains("SELECT SUM(a.amount)"));
        }
    }

    #[test]
    fn payables_aging_offsets_only_posted_advance_applications_as_of_report_date() {
        let query = aging_report_sql(false);
        assert!(query.contains("FROM supplier_advance_allocations aa"));
        assert!(query.contains("aj.status='POSTED'"));
        assert!(query.contains("aj.effective_date <= COALESCE($2::date,CURRENT_DATE)"));
        assert!(query.contains("LEFT JOIN advance_totals at"));
    }

    #[test]
    fn receivables_aging_does_not_reference_supplier_advance_allocations() {
        let query = aging_report_sql(true);
        assert!(!query.contains("supplier_advance_allocations"));
        assert!(query.contains("SELECT NULL::uuid AS tenant_id"));
    }

    #[tokio::test]
    async fn aging_report_uses_posted_settlements_and_effective_advances_as_of_date() {
        use serde_json::Value;
        use sqlx::{Row, postgres::PgPoolOptions};
        use std::env;

        let url =
            env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("connect to isolated PostgreSQL");
        let mut tx = pool.begin().await.expect("begin disposable report fixture");

        for statement in [
            "CREATE TEMP TABLE sales_invoices (id uuid, tenant_id uuid, invoice_number text, customer_id uuid, currency text, due_date date, total_amount numeric(20,4), created_at timestamptz, status text)",
            "CREATE TEMP TABLE customer_receipt_allocations (tenant_id uuid, invoice_id uuid, receipt_id uuid, amount numeric(20,4))",
            "CREATE TEMP TABLE customer_receipts (id uuid, tenant_id uuid, status text, received_on date)",
            "CREATE TEMP TABLE supplier_invoices (id uuid, tenant_id uuid, invoice_number text, supplier_id uuid, currency text, due_date date, total_amount numeric(20,4), created_at timestamptz, status text)",
            "CREATE TEMP TABLE supplier_payment_allocations (tenant_id uuid, invoice_id uuid, payment_id uuid, amount numeric(20,4))",
            "CREATE TEMP TABLE supplier_payments (id uuid, tenant_id uuid, status text, paid_on date)",
            "CREATE TEMP TABLE supplier_advance_allocations (tenant_id uuid, invoice_id uuid, journal_id uuid, amount numeric(20,4))",
            "CREATE TEMP TABLE journal_entries (id uuid, tenant_id uuid, status text, effective_date date)",
        ] {
            sqlx::query(statement)
                .execute(&mut *tx)
                .await
                .expect("create isolated aging fixture table");
        }

        let tenant = Uuid::new_v4();
        let other_tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let supplier = Uuid::new_v4();
        let ar_current = Uuid::new_v4();
        let ar_overdue = Uuid::new_v4();
        let ar_paid = Uuid::new_v4();
        let ar_future = Uuid::new_v4();
        let ar_asof_late = Uuid::new_v4();
        let ar_other_tenant = Uuid::new_v4();
        let ar_posted_receipt = Uuid::new_v4();
        let ar_future_receipt = Uuid::new_v4();
        let ar_draft_receipt = Uuid::new_v4();
        let ar_paid_receipt = Uuid::new_v4();

        for (invoice_id, number, invoice_tenant, due_date, total, created_at) in [
            (
                ar_current,
                "AR-CURRENT",
                tenant,
                "2026-12-01",
                "100.0000",
                "2026-11-15 12:00:00+00",
            ),
            (
                ar_overdue,
                "AR-OVERDUE",
                tenant,
                "2026-10-15",
                "200.0000",
                "2026-10-01 12:00:00+00",
            ),
            (
                ar_paid,
                "AR-PAID",
                tenant,
                "2026-11-01",
                "50.0000",
                "2026-10-01 12:00:00+00",
            ),
            (
                ar_future,
                "AR-FUTURE",
                tenant,
                "2026-12-20",
                "500.0000",
                "2026-12-02 12:00:00+00",
            ),
            (
                ar_asof_late,
                "AR-ASOF-LATE",
                tenant,
                "2026-12-01",
                "10.0000",
                "2026-12-01 23:59:59+00",
            ),
            (
                ar_other_tenant,
                "AR-OTHER",
                other_tenant,
                "2026-11-01",
                "999.0000",
                "2026-10-01 12:00:00+00",
            ),
        ] {
            sqlx::query("INSERT INTO sales_invoices(id,tenant_id,invoice_number,customer_id,currency,due_date,total_amount,created_at,status) VALUES($1,$2,$3,$4,'USD',$5::date,$6::numeric,$7::timestamptz,'POSTED')")
                .bind(invoice_id)
                .bind(invoice_tenant)
                .bind(number)
                .bind(customer)
                .bind(due_date)
                .bind(total)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .expect("insert AR fixture invoice");
        }

        for (receipt_id, status, received_on) in [
            (ar_posted_receipt, "POSTED", "2026-12-01"),
            (ar_future_receipt, "POSTED", "2026-12-02"),
            (ar_draft_receipt, "DRAFT", "2026-11-30"),
            (ar_paid_receipt, "POSTED", "2026-11-30"),
        ] {
            sqlx::query("INSERT INTO customer_receipts(id,tenant_id,status,received_on) VALUES($1,$2,$3,$4::date)")
                .bind(receipt_id)
                .bind(tenant)
                .bind(status)
                .bind(received_on)
                .execute(&mut *tx)
                .await
                .expect("insert AR receipt fixture");
        }
        for (invoice_id, receipt_id, amount) in [
            (ar_current, ar_posted_receipt, "30.0000"),
            (ar_current, ar_future_receipt, "10.0000"),
            (ar_current, ar_draft_receipt, "20.0000"),
            (ar_overdue, ar_posted_receipt, "50.0000"),
            (ar_paid, ar_paid_receipt, "50.0000"),
        ] {
            sqlx::query("INSERT INTO customer_receipt_allocations(tenant_id,invoice_id,receipt_id,amount) VALUES($1,$2,$3,$4::numeric)")
                .bind(tenant)
                .bind(invoice_id)
                .bind(receipt_id)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .expect("insert AR allocation fixture");
        }

        let ar = sqlx::query(&aging_report_sql(true))
            .bind(tenant)
            .bind(Some("2026-12-01"))
            .fetch_one(&mut *tx)
            .await
            .expect("execute AR aging report against PostgreSQL fixture");
        let ar_invoices = ar.get::<sqlx::types::Json<Value>, _>("invoices").0;
        let ar_totals = ar
            .get::<sqlx::types::Json<Value>, _>("totals_by_currency")
            .0;
        let ar_rows = ar_invoices.as_array().expect("AR invoice array");
        assert_eq!(
            ar_rows.len(),
            3,
            "fully paid, next-day and other-tenant invoices are excluded; as-of-day late invoices remain included"
        );
        let ar_summary = &ar_totals.as_array().expect("AR summary array")[0];
        assert_eq!(ar_summary["total"], "230.0000");
        assert_eq!(ar_summary["current"], "80.0000");
        assert_eq!(ar_summary["days_31_60"], "150.0000");
        assert_eq!(ar.get::<String, _>("as_of"), "2026-12-01");

        let ap_invoice = Uuid::new_v4();
        let ap_other_tenant = Uuid::new_v4();
        let posted_payment = Uuid::new_v4();
        let future_payment = Uuid::new_v4();
        let draft_payment = Uuid::new_v4();
        let posted_advance = Uuid::new_v4();
        let future_advance = Uuid::new_v4();
        let draft_advance = Uuid::new_v4();
        sqlx::query("INSERT INTO supplier_invoices(id,tenant_id,invoice_number,supplier_id,currency,due_date,total_amount,created_at,status) VALUES($1,$2,'AP-OPEN',$3,'USD','2026-11-01',500,'2026-10-01 12:00:00+00','POSTED'),($4,$5,'AP-OTHER',$3,'USD','2026-11-01',999,'2026-10-01 12:00:00+00','POSTED')")
            .bind(ap_invoice)
            .bind(tenant)
            .bind(supplier)
            .bind(ap_other_tenant)
            .bind(other_tenant)
            .execute(&mut *tx)
            .await
            .expect("insert AP invoices");
        for (payment_id, status, paid_on) in [
            (posted_payment, "POSTED", "2026-11-30"),
            (future_payment, "POSTED", "2026-12-02"),
            (draft_payment, "DRAFT", "2026-11-30"),
        ] {
            sqlx::query("INSERT INTO supplier_payments(id,tenant_id,status,paid_on) VALUES($1,$2,$3,$4::date)")
                .bind(payment_id)
                .bind(tenant)
                .bind(status)
                .bind(paid_on)
                .execute(&mut *tx)
                .await
                .expect("insert AP payment fixture");
        }
        for (payment_id, amount) in [
            (posted_payment, "100.0000"),
            (future_payment, "25.0000"),
            (draft_payment, "10.0000"),
        ] {
            sqlx::query("INSERT INTO supplier_payment_allocations(tenant_id,invoice_id,payment_id,amount) VALUES($1,$2,$3,$4::numeric)")
                .bind(tenant)
                .bind(ap_invoice)
                .bind(payment_id)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .expect("insert AP payment allocation");
        }
        for (journal_id, status, effective_date, amount) in [
            (posted_advance, "POSTED", "2026-12-01", "50.0000"),
            (future_advance, "POSTED", "2026-12-02", "20.0000"),
            (draft_advance, "DRAFT", "2026-11-30", "30.0000"),
        ] {
            sqlx::query("INSERT INTO journal_entries(id,tenant_id,status,effective_date) VALUES($1,$2,$3,$4::date)")
                .bind(journal_id)
                .bind(tenant)
                .bind(status)
                .bind(effective_date)
                .execute(&mut *tx)
                .await
                .expect("insert AP journal fixture");
            sqlx::query("INSERT INTO supplier_advance_allocations(tenant_id,invoice_id,journal_id,amount) VALUES($1,$2,$3,$4::numeric)")
                .bind(tenant)
                .bind(ap_invoice)
                .bind(journal_id)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .expect("insert AP advance allocation");
        }

        let ap = sqlx::query(&aging_report_sql(false))
            .bind(tenant)
            .bind(Some("2026-12-01"))
            .fetch_one(&mut *tx)
            .await
            .expect("execute AP aging report against PostgreSQL fixture");
        let ap_invoices = ap.get::<sqlx::types::Json<Value>, _>("invoices").0;
        let ap_totals = ap
            .get::<sqlx::types::Json<Value>, _>("totals_by_currency")
            .0;
        assert_eq!(ap_invoices.as_array().expect("AP invoice array").len(), 1);
        let ap_summary = &ap_totals.as_array().expect("AP summary array")[0];
        assert_eq!(ap_summary["total"], "350.0000");
        assert_eq!(ap_summary["days_1_30"], "350.0000");

        tx.rollback()
            .await
            .expect("rollback disposable aging fixture");
        pool.close().await;
    }
}

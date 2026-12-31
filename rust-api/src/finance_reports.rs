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
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    offset: u32,
}

const DEFAULT_LIMIT: u32 = 100;
const MAX_LIMIT: u32 = 1000;

fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

async fn begin_report<'a>(
    pool: &'a PgPool,
    tenant_id: Uuid,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    // Reports run multiple aggregate queries on the same transaction; a single
    // repeatable-read snapshot keeps details, totals and balance checks
    // consistent with one another. Must run before any query in the transaction.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant_id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/finance/reports/receivables-aging", get(receivables_aging))
        .route("/finance/reports/payables-aging", get(payables_aging))
        .route("/accounting/reports/trial-balance", get(trial_balance))
}

/// Returns the advance-allocation join fragment and its total column expression
/// for the payables aging path. Receivables has no advance allocations.
///
/// Replaces the old per-invoice `LEFT JOIN LATERAL` correlated subquery with a
/// single non-correlated `GROUP BY` subquery joined once on `invoice_id`:
/// PostgreSQL scans `supplier_advance_allocations`/`journal_entries` once,
/// aggregates per invoice, and hash-joins the result to the invoice rows
/// instead of running a correlated subquery for every invoice row.
fn advance_allocation_expr(receivables: bool) -> (&'static str, &'static str) {
    if receivables {
        ("", "0::numeric")
    } else {
        (
            "LEFT JOIN (\
                 SELECT aa.invoice_id, COALESCE(SUM(aa.amount), 0) AS advance_total \
                 FROM supplier_advance_allocations aa \
                 JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id \
                 WHERE aa.tenant_id=$1 \
                   AND aj.status='POSTED' AND aj.effective_date <= COALESCE($2::date,CURRENT_DATE) \
                 GROUP BY aa.invoice_id\
             ) adv ON adv.invoice_id=i.id",
            "COALESCE(adv.advance_total, 0)",
        )
    }
}

async fn aging_report(
    state: AppState,
    headers: HeaderMap,
    query: AsOfQuery,
    receivables: bool,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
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
    if query.limit < 1 || query.limit > MAX_LIMIT {
        return domain::error_response(StatusCode::BAD_REQUEST, "limit must be between 1 and 1000");
    }
    let mut tx = match begin_report(&pool, principal.tenant_id).await {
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

    let (advance_join, advance_total) = advance_allocation_expr(receivables);

    // Single aggregation subquery per allocation type: settlement allocations
    // (and, for payables, supplier advance allocations) are aggregated once per
    // invoice in a non-correlated GROUP BY subquery and joined on invoice_id.
    // Both the detail projection and the currency summary reuse this one
    // per-invoice aggregation, so the allocation tables are scanned once per
    // report instead of once per invoice row as with the old LATERAL form.
    let cte_sql = format!(
        "WITH invoice_aggs AS (\
             SELECT \
                 i.id, \
                 i.invoice_number, \
                 i.{party_column} AS party_id, \
                 i.currency, \
                 i.due_date, \
                 i.total_amount, \
                 i.created_at, \
                 COALESCE(ag.allocation_total, 0) AS allocation_total, \
                 {advance_total} AS advance_total, \
                 (i.total_amount - COALESCE(ag.allocation_total, 0) - {advance_total}) AS outstanding, \
                 GREATEST((COALESCE($2::date,CURRENT_DATE) - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE))),0)::int AS days_overdue, \
                 CASE WHEN COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) >= COALESCE($2::date,CURRENT_DATE) THEN 'CURRENT' \
                      WHEN COALESCE($2::date,CURRENT_DATE) - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 30 THEN 'DAYS_1_30' \
                      WHEN COALESCE($2::date,CURRENT_DATE) - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 60 THEN 'DAYS_31_60' \
                      WHEN COALESCE($2::date,CURRENT_DATE) - COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) <= 90 THEN 'DAYS_61_90' \
                      ELSE 'OVER_90' END AS aging_bucket, \
                 (COALESCE(i.due_date,COALESCE($2::date,CURRENT_DATE)) >= COALESCE($2::date,CURRENT_DATE)) AS is_current \
             FROM {invoice_table} i \
             LEFT JOIN (\
                 SELECT a.invoice_id, COALESCE(SUM(a.amount), 0) AS allocation_total \
                 FROM {allocation_table} a \
                 JOIN {settlement_table} s ON s.tenant_id=a.tenant_id AND s.id=a.{allocation_doc_column} \
                 WHERE a.tenant_id=$1 \
                   AND s.status='POSTED' AND s.{settlement_date_column} <= COALESCE($2::date,CURRENT_DATE) \
                 GROUP BY a.invoice_id\
             ) ag ON ag.invoice_id=i.id \
             {advance_join} \
             WHERE i.tenant_id=$1 AND i.status='POSTED' \
               AND i.created_at < (COALESCE($2::date,CURRENT_DATE) + interval '1 day')\
         )"
    );

    // Detail page: open items only, bounded by limit/offset.
    let detail_sql = format!(
        "{cte_sql} \
         SELECT id, invoice_number, party_id, currency, due_date::text AS due_date, \
                total_amount::text AS invoice_total, outstanding::text AS outstanding, \
                days_overdue, aging_bucket \
         FROM invoice_aggs \
         WHERE outstanding > 0 \
         ORDER BY currency, due_date NULLS LAST, invoice_number \
         LIMIT $3 OFFSET $4",
        cte_sql = cte_sql,
    );
    let details = match sqlx::query(sqlx::AssertSqlSafe(detail_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(query.as_of.as_deref())
        .bind(query.limit as i32)
        .bind(query.offset as i32)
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

    // Summary: reuses the same invoice_aggs aggregation, no second correlated pass.
    let summary_sql = format!(
        "{cte_sql} \
         SELECT currency, SUM(outstanding)::text AS total, \
                COALESCE(SUM(outstanding) FILTER (WHERE is_current), 0)::text AS current, \
                COALESCE(SUM(outstanding) FILTER (WHERE NOT is_current AND days_overdue <= 30), 0)::text AS days_1_30, \
                COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 31 AND 60), 0)::text AS days_31_60, \
                COALESCE(SUM(outstanding) FILTER (WHERE days_overdue BETWEEN 61 AND 90), 0)::text AS days_61_90, \
                COALESCE(SUM(outstanding) FILTER (WHERE days_overdue > 90), 0)::text AS over_90 \
         FROM invoice_aggs \
         WHERE outstanding > 0 \
         GROUP BY currency ORDER BY currency",
        cte_sql = cte_sql,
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
                "invoice_id": row.get::<Uuid, _>("id"),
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
                    "as_of must be a valid YYYY-MM-DD date",
                );
            }
        };
    Json(json!({
        "as_of": as_of,
        "basis": if receivables { "ACCOUNTS_RECEIVABLE" } else { "ACCOUNTS_PAYABLE" },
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
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let permission = "accounting.journals.read";
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    if query.limit < 1 || query.limit > MAX_LIMIT {
        return domain::error_response(StatusCode::BAD_REQUEST, "limit must be between 1 and 1000");
    }
    let mut tx = match begin_report(&pool, principal.tenant_id).await {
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
    use super::{advance_allocation_expr, begin_report};
    use crate::test_support::connect_pools;
    use sqlx::{PgPool, Postgres, Transaction};
    use uuid::Uuid;

    async fn seed_posted_journal(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        period: Uuid,
        debit_account: Uuid,
        credit_account: Uuid,
        amount: &str,
    ) {
        let mut tx = admin.begin().await.expect("begin journal fixture");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await
            .expect("set tenant context for journal fixture");
        let journal = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO journal_entries
                (id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency)
             VALUES($1,$2,$3,$4,$5,CURRENT_DATE,'Report snapshot fixture','MMK')",
        )
        .bind(journal)
        .bind(tenant)
        .bind(period)
        .bind(user)
        .bind(format!("J-{}", journal.simple()))
        .execute(&mut *tx)
        .await
        .expect("seed fixture draft journal");
        for (line, account, debit, credit) in [
            (1, debit_account, amount, "0"),
            (2, credit_account, "0", amount),
        ] {
            sqlx::query(
                "INSERT INTO journal_lines
                    (id,tenant_id,journal_id,account_id,line_number,debit,credit)
                 VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)",
            )
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(journal)
            .bind(account)
            .bind(line)
            .bind(debit)
            .bind(credit)
            .execute(&mut *tx)
            .await
            .expect("seed fixture journal line");
        }
        sqlx::query(
            "UPDATE journal_entries SET status='POSTED', posted_at=now() WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(journal)
        .execute(&mut *tx)
        .await
        .expect("post fixture journal");
        tx.commit().await.expect("commit journal fixture");
    }

    async fn posted_debit_total(tx: &mut Transaction<'_, Postgres>, tenant: Uuid) -> String {
        sqlx::query_scalar(
            "SELECT COALESCE(SUM(l.debit),0)::text
               FROM journal_lines l
               JOIN journal_entries j ON j.tenant_id=l.tenant_id AND j.id=l.journal_id
              WHERE l.tenant_id=$1 AND j.status='POSTED'",
        )
        .bind(tenant)
        .fetch_one(&mut **tx)
        .await
        .expect("sum posted debits")
    }

    #[tokio::test]
    async fn begin_report_holds_one_repeatable_read_snapshot_across_statements() {
        let (admin, runtime) = connect_pools().await;
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,$2,$3)")
            .bind(tenant)
            .bind("Report snapshot fixture")
            .bind(format!("report-snapshot-{tenant}"))
            .execute(&admin)
            .await
            .expect("create report fixture tenant");
        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','Report fixture user')",
        )
        .bind(user)
        .bind(tenant)
        .bind(format!("report-{user}@example.test"))
        .execute(&admin)
        .await
        .expect("create report fixture user");

        let period = Uuid::new_v4();
        let debit_account = Uuid::new_v4();
        let credit_account = Uuid::new_v4();
        let mut setup = admin.begin().await.expect("begin report ledger fixture");
        sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
            .bind(tenant.to_string())
            .execute(&mut *setup)
            .await
            .expect("set tenant context for report fixture");
        sqlx::query(
            "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on)
             VALUES($1,$2,$3,CURRENT_DATE,CURRENT_DATE)",
        )
        .bind(period)
        .bind(tenant)
        .bind(format!("Report snapshot {period}"))
        .execute(&mut *setup)
        .await
        .expect("seed report accounting period");
        for (account, code, name, account_type, normal_balance) in [
            (debit_account, "1000", "Cash", "ASSET", "DEBIT"),
            (credit_account, "2000", "Payable", "LIABILITY", "CREDIT"),
        ] {
            sqlx::query(
                "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance)
                 VALUES($1,$2,$3,$4,$5,$6)",
            )
            .bind(account)
            .bind(tenant)
            .bind(code)
            .bind(name)
            .bind(account_type)
            .bind(normal_balance)
            .execute(&mut *setup)
            .await
            .expect("seed report ledger account");
        }
        setup.commit().await.expect("commit report ledger fixture");

        seed_posted_journal(
            &admin,
            tenant,
            user,
            period,
            debit_account,
            credit_account,
            "100.0000",
        )
        .await;

        let mut report = begin_report(&runtime, tenant)
            .await
            .expect("begin report transaction");
        assert_eq!(posted_debit_total(&mut report, tenant).await, "100.0000");
        let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
            .fetch_one(&mut *report)
            .await
            .expect("read report transaction isolation");
        assert_eq!(isolation, "repeatable read");

        seed_posted_journal(
            &admin,
            tenant,
            user,
            period,
            debit_account,
            credit_account,
            "50.0000",
        )
        .await;

        assert_eq!(posted_debit_total(&mut report, tenant).await, "100.0000");
        report.commit().await.expect("commit report transaction");

        let mut fresh = begin_report(&runtime, tenant)
            .await
            .expect("begin fresh report transaction");
        assert_eq!(posted_debit_total(&mut fresh, tenant).await, "150.0000");
        fresh
            .commit()
            .await
            .expect("commit fresh report transaction");

        admin.close().await;
        runtime.close().await;
    }

    #[test]
    fn payables_aging_aggregates_advance_allocations_once_per_invoice() {
        let (join_fragment, expression) = advance_allocation_expr(false);
        // Non-correlated GROUP BY subquery joined once on invoice_id; no LATERAL.
        assert!(join_fragment.contains("supplier_advance_allocations"));
        assert!(join_fragment.contains("journal_entries"));
        assert!(join_fragment.contains("GROUP BY aa.invoice_id"));
        assert!(join_fragment.contains("adv.invoice_id=i.id"));
        assert!(!join_fragment.contains("LATERAL"));
        assert!(join_fragment.contains("aj.status='POSTED'"));
        assert!(join_fragment.contains("aj.effective_date <= COALESCE($2::date,CURRENT_DATE)"));
        assert_eq!(expression, "COALESCE(adv.advance_total, 0)");
    }

    #[test]
    fn receivables_aging_does_not_apply_supplier_advance_offsets() {
        let (join_fragment, expression) = advance_allocation_expr(true);
        assert_eq!((join_fragment, expression), ("", "0::numeric"));
    }
}

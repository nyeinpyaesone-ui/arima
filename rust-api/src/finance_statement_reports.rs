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
    let tx = domain::begin_tenant(pool, principal.tenant_id).await?;
    let checked = domain::authorize_principal(&principal, "accounting.journals.read")?;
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
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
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
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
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
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::http::Method;
    use serde_json::json;
    use sqlx::{PgPool, Postgres, Transaction};

    struct Scope {
        tenant: Uuid,
        user: Uuid,
        period: Uuid,
        cash_acct: Uuid,
        ar_acct: Uuid,
        revenue_acct: Uuid,
        expense_acct: Uuid,
        ap_acct: Uuid,
        equity_acct: Uuid,
    }

    struct LineSpec<'a> {
        line_number: i32,
        account: Uuid,
        debit: &'a str,
        credit: &'a str,
        description: &'a str,
    }

    struct JournalSpec<'a> {
        number: &'a str,
        date: &'a str,
        currency: &'a str,
        status: &'a str,
        lines: &'a [LineSpec<'a>],
    }

    async fn seed_account(
        admin: &PgPool,
        tenant: Uuid,
        code: &str,
        name: &str,
        account_type: &str,
        normal_balance: &str,
    ) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance) VALUES($1,$2,$3,$4,$5,$6) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(code)
        .bind(name)
        .bind(account_type)
        .bind(normal_balance)
        .fetch_one(admin)
        .await
        .expect("seed statement report account")
    }

    async fn seed_scope(admin: &PgPool, tenant: Uuid, user: Uuid) -> Scope {
        let period = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on,status) VALUES($1,$2,'FY2026','2026-01-01','2027-12-31','OPEN') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed statement period");
        let cash_acct = seed_account(admin, tenant, "1000", "Cash", "ASSET", "DEBIT").await;
        let ar_acct = seed_account(
            admin,
            tenant,
            "1100",
            "Accounts Receivable",
            "ASSET",
            "DEBIT",
        )
        .await;
        let revenue_acct =
            seed_account(admin, tenant, "4000", "Revenue", "REVENUE", "CREDIT").await;
        let expense_acct = seed_account(admin, tenant, "5000", "Expense", "EXPENSE", "DEBIT").await;
        let ap_acct = seed_account(
            admin,
            tenant,
            "2000",
            "Accounts Payable",
            "LIABILITY",
            "CREDIT",
        )
        .await;
        let equity_acct = seed_account(admin, tenant, "3000", "Capital", "EQUITY", "CREDIT").await;
        Scope {
            tenant,
            user,
            period,
            cash_acct,
            ar_acct,
            revenue_acct,
            expense_acct,
            ap_acct,
            equity_acct,
        }
    }

    async fn seed_journal(admin: &PgPool, scope: &Scope, spec: &JournalSpec<'_>) -> Uuid {
        let id = Uuid::new_v4();
        let mut tx = admin.begin().await.expect("begin journal seed tx");
        // Posted journals are immutable under production triggers; fixture seeding
        // needs replica-mode to insert exact historical posted ledger lines.
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .expect("disable triggers for posted journal fixture");
        sqlx::query(
            "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency,status,posted_at) \
             VALUES($1,$2,$3,$4,$5,$6::date,'Statement fixture',$7,$8,CASE WHEN $8='POSTED' THEN now() ELSE NULL END)",
        )
        .bind(id)
        .bind(scope.tenant)
        .bind(scope.period)
        .bind(scope.user)
        .bind(spec.number)
        .bind(spec.date)
        .bind(spec.currency)
        .bind(spec.status)
        .execute(&mut *tx)
        .await
        .expect("insert journal header");
        if spec.status == "POSTED" {
            for line in spec.lines {
                sqlx::query(
                    "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) \
                     VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)",
                )
                .bind(Uuid::new_v4())
                .bind(scope.tenant)
                .bind(id)
                .bind(line.account)
                .bind(line.line_number)
                .bind(line.description)
                .bind(line.debit)
                .bind(line.credit)
                .execute(&mut *tx)
                .await
                .expect("insert journal line");
            }
        }
        tx.commit().await.expect("commit journal fixture");
        id
    }

    #[allow(dead_code)]
    async fn set_replica_mode(tx: &mut Transaction<'_, Postgres>) {
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut **tx)
            .await
            .expect("enable replica mode for fixture");
    }

    fn app_for(runtime: &PgPool) -> axum::Router {
        Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            })
    }

    #[tokio::test]
    async fn income_statement_reports_correct_revenue_expenses_and_tenant_isolation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "is-A", &["accounting.journals.read"]).await;
        let who_b = seed_identity(&admin, "is-B", &["accounting.journals.read"]).await;
        let scope = seed_scope(&admin, who.tenant, who.user).await;
        let scope_b = seed_scope(&admin, who_b.tenant, who_b.user).await;

        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J1",
                date: "2027-03-10",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "1000",
                        credit: "0",
                        description: "J1 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "1000",
                        description: "J1 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J2",
                date: "2027-03-15",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.expense_acct,
                        debit: "300",
                        credit: "0",
                        description: "J2 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "300",
                        description: "J2 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J3",
                date: "2027-03-20",
                currency: "MMK",
                status: "DRAFT",
                lines: &[LineSpec {
                    line_number: 1,
                    account: scope.expense_acct,
                    debit: "999",
                    credit: "0",
                    description: "draft",
                }],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J4",
                date: "2027-03-12",
                currency: "USD",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.expense_acct,
                        debit: "75.25",
                        credit: "0",
                        description: "J4 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "200",
                        description: "J4 line 2",
                    },
                    LineSpec {
                        line_number: 3,
                        account: scope.cash_acct,
                        debit: "124.75",
                        credit: "0",
                        description: "J4 line 3",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope_b,
            &JournalSpec {
                number: "J7",
                date: "2027-03-11",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope_b.cash_acct,
                        debit: "8888",
                        credit: "0",
                        description: "J7 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope_b.revenue_acct,
                        debit: "0",
                        credit: "8888",
                        description: "J7 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope_b,
            &JournalSpec {
                number: "J8",
                date: "2027-03-10",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope_b.expense_acct,
                        debit: "88",
                        credit: "0",
                        description: "J8 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope_b.cash_acct,
                        debit: "0",
                        credit: "88",
                        description: "J8 line 2",
                    },
                ],
            },
        )
        .await;

        let app = app_for(&runtime);
        let uri =
            "/api/v1/accounting/reports/income-statement?from_date=2027-01-01&as_of=2027-12-31";

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status, body) = send_json(&app, Method::GET, uri, &who.token, None, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "income statement query failed: {body}"
        );
        let accounts = body["accounts"].as_array().expect("accounts array");
        assert_eq!(accounts.len(), 4);
        assert_eq!(
            accounts[0],
            json!({"currency":"MMK","account_type":"EXPENSE","code":"5000","name":"Expense","net_activity":"300.0000"})
        );
        assert_eq!(
            accounts[1],
            json!({"currency":"MMK","account_type":"REVENUE","code":"4000","name":"Revenue","net_activity":"1300.0000"})
        );
        assert_eq!(
            accounts[2],
            json!({"currency":"USD","account_type":"EXPENSE","code":"5000","name":"Expense","net_activity":"75.2500"})
        );
        assert_eq!(
            accounts[3],
            json!({"currency":"USD","account_type":"REVENUE","code":"4000","name":"Revenue","net_activity":"200.0000"})
        );
        let totals = body["totals_by_currency"]
            .as_array()
            .expect("totals_by_currency array");
        assert_eq!(totals.len(), 2);
        assert_eq!(
            totals[0],
            json!({"currency":"MMK","revenue":"1300.0000","expenses":"300.0000","net_income":"1000.0000"})
        );
        assert_eq!(
            totals[1],
            json!({"currency":"USD","revenue":"200.0000","expenses":"75.2500","net_income":"124.7500"})
        );

        crate::auth::test_select_issuer(&who_b.issuer).await;
        let (status_b, body_b) = send_json(&app, Method::GET, uri, &who_b.token, None, None).await;
        assert_eq!(status_b, StatusCode::OK);
        let accounts_b = body_b["accounts"].as_array().expect("accounts_b array");
        assert_eq!(accounts_b.len(), 2);
        assert_eq!(
            accounts_b[0],
            json!({"currency":"MMK","account_type":"EXPENSE","code":"5000","name":"Expense","net_activity":"88.0000"})
        );
        assert_eq!(
            accounts_b[1],
            json!({"currency":"MMK","account_type":"REVENUE","code":"4000","name":"Revenue","net_activity":"8888.0000"})
        );
        let totals_b = body_b["totals_by_currency"]
            .as_array()
            .expect("totals_b array");
        assert_eq!(
            totals_b[0],
            json!({"currency":"MMK","revenue":"8888.0000","expenses":"88.0000","net_income":"8800.0000"})
        );

        who.finish().await;
        who_b.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn balance_sheet_reports_correct_balances_and_tenant_isolation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "bs-A", &["accounting.journals.read"]).await;
        let who_b = seed_identity(&admin, "bs-B", &["accounting.journals.read"]).await;
        let scope = seed_scope(&admin, who.tenant, who.user).await;
        let scope_b = seed_scope(&admin, who_b.tenant, who_b.user).await;

        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J1",
                date: "2026-01-15",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "5000",
                        credit: "0",
                        description: "J1 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.equity_acct,
                        debit: "0",
                        credit: "5000",
                        description: "J1 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J2",
                date: "2026-02-10",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.ar_acct,
                        debit: "1200",
                        credit: "0",
                        description: "J2 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "1200",
                        description: "J2 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J3",
                date: "2026-03-05",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "800",
                        credit: "0",
                        description: "J3 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.ap_acct,
                        debit: "0",
                        credit: "800",
                        description: "J3 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J4",
                date: "2026-03-20",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.expense_acct,
                        debit: "200",
                        credit: "0",
                        description: "J4 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.cash_acct,
                        debit: "0",
                        credit: "200",
                        description: "J4 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J5",
                date: "2026-04-01",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "999",
                        credit: "0",
                        description: "after cutoff",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.equity_acct,
                        debit: "0",
                        credit: "999",
                        description: "after cutoff",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J6",
                date: "2026-02-15",
                currency: "USD",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "300",
                        credit: "0",
                        description: "J6 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.ap_acct,
                        debit: "0",
                        credit: "300",
                        description: "J6 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J7",
                date: "2026-02-20",
                currency: "USD",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "50",
                        credit: "0",
                        description: "J7 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.equity_acct,
                        debit: "0",
                        credit: "50",
                        description: "J7 line 2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope_b,
            &JournalSpec {
                number: "JB1",
                date: "2026-02-01",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope_b.cash_acct,
                        debit: "777",
                        credit: "0",
                        description: "JB1 line 1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope_b.equity_acct,
                        debit: "0",
                        credit: "777",
                        description: "JB1 line 2",
                    },
                ],
            },
        )
        .await;

        let app = app_for(&runtime);
        let uri = "/api/v1/accounting/reports/balance-sheet?as_of=2026-03-31";

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status, body) = send_json(&app, Method::GET, uri, &who.token, None, None).await;
        assert_eq!(status, StatusCode::OK, "balance sheet query failed: {body}");
        let accounts = body["accounts"].as_array().expect("accounts array");
        assert_eq!(accounts.len(), 7);
        assert_eq!(
            accounts[0],
            json!({"currency":"MMK","account_type":"ASSET","code":"1000","name":"Cash","balance":"5600.0000"})
        );
        assert_eq!(
            accounts[1],
            json!({"currency":"MMK","account_type":"ASSET","code":"1100","name":"Accounts Receivable","balance":"1200.0000"})
        );
        assert_eq!(
            accounts[2],
            json!({"currency":"MMK","account_type":"EQUITY","code":"3000","name":"Capital","balance":"5000.0000"})
        );
        assert_eq!(
            accounts[3],
            json!({"currency":"MMK","account_type":"LIABILITY","code":"2000","name":"Accounts Payable","balance":"800.0000"})
        );
        assert_eq!(
            accounts[4],
            json!({"currency":"USD","account_type":"ASSET","code":"1000","name":"Cash","balance":"350.0000"})
        );
        assert_eq!(
            accounts[5],
            json!({"currency":"USD","account_type":"EQUITY","code":"3000","name":"Capital","balance":"50.0000"})
        );
        assert_eq!(
            accounts[6],
            json!({"currency":"USD","account_type":"LIABILITY","code":"2000","name":"Accounts Payable","balance":"300.0000"})
        );
        let totals = body["totals_by_currency"]
            .as_array()
            .expect("totals_by_currency array");
        assert_eq!(totals.len(), 2);
        assert_eq!(
            totals[0],
            json!({"currency":"MMK","assets":"6800.0000","liabilities":"800.0000","equity":"5000.0000"})
        );
        assert_eq!(
            totals[1],
            json!({"currency":"USD","assets":"350.0000","liabilities":"300.0000","equity":"50.0000"})
        );

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status_early, body_early) = send_json(
            &app,
            Method::GET,
            "/api/v1/accounting/reports/balance-sheet?as_of=2026-01-31",
            &who.token,
            None,
            None,
        )
        .await;
        assert_eq!(status_early, StatusCode::OK);
        let early_accounts = body_early["accounts"].as_array().expect("early accounts");
        assert_eq!(early_accounts.len(), 2);
        assert_eq!(
            early_accounts[0],
            json!({"currency":"MMK","account_type":"ASSET","code":"1000","name":"Cash","balance":"5000.0000"})
        );
        assert_eq!(
            early_accounts[1],
            json!({"currency":"MMK","account_type":"EQUITY","code":"3000","name":"Capital","balance":"5000.0000"})
        );

        crate::auth::test_select_issuer(&who_b.issuer).await;
        let (status_b, body_b) = send_json(&app, Method::GET, uri, &who_b.token, None, None).await;
        assert_eq!(status_b, StatusCode::OK);
        let accounts_b = body_b["accounts"].as_array().expect("accounts_b array");
        assert_eq!(accounts_b.len(), 2);
        assert_eq!(
            accounts_b[0],
            json!({"currency":"MMK","account_type":"ASSET","code":"1000","name":"Cash","balance":"777.0000"})
        );
        assert_eq!(
            accounts_b[1],
            json!({"currency":"MMK","account_type":"EQUITY","code":"3000","name":"Capital","balance":"777.0000"})
        );

        who.finish().await;
        who_b.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn account_activity_reports_correct_ledger_activity() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "aa-A", &["accounting.journals.read"]).await;
        let foreign_tenant = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,$2,$3)")
            .bind(foreign_tenant)
            .bind(format!("Activity foreign tenant {foreign_tenant}"))
            .bind(format!("activity-foreign-{foreign_tenant}"))
            .execute(&admin)
            .await
            .expect("create foreign tenant");
        let scope = seed_scope(&admin, who.tenant, who.user).await;
        let scope_b = seed_scope(&admin, foreign_tenant, who.user).await;

        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J_C",
                date: "2026-03-01",
                currency: "USD",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "12.50",
                        credit: "0",
                        description: "c-line-1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "12.50",
                        description: "c-line-2",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J_A",
                date: "2026-03-10",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "100",
                        credit: "0",
                        description: "Journal line",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "100",
                        description: "Journal line",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J_B",
                date: "2026-03-10",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "15",
                        credit: "0",
                        description: "b-line-1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "40",
                        description: "b-line-2",
                    },
                    LineSpec {
                        line_number: 3,
                        account: scope.cash_acct,
                        debit: "25",
                        credit: "0",
                        description: "b-line-3",
                    },
                ],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J_DRAFT",
                date: "2026-03-05",
                currency: "MMK",
                status: "DRAFT",
                lines: &[LineSpec {
                    line_number: 1,
                    account: scope.cash_acct,
                    debit: "777",
                    credit: "0",
                    description: "draft",
                }],
            },
        )
        .await;
        seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "J_AFTER",
                date: "2026-03-20",
                currency: "MMK",
                status: "POSTED",
                lines: &[
                    LineSpec {
                        line_number: 1,
                        account: scope.cash_acct,
                        debit: "50",
                        credit: "0",
                        description: "after-line-1",
                    },
                    LineSpec {
                        line_number: 2,
                        account: scope.revenue_acct,
                        debit: "0",
                        credit: "50",
                        description: "after-line-2",
                    },
                ],
            },
        )
        .await;

        let app = app_for(&runtime);
        let uri = format!("/api/v1/accounting/accounts/{}/activity", scope.cash_acct);

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status, body) = send_json(
            &app,
            Method::GET,
            &format!("{uri}?from_date=2026-03-01&as_of=2026-03-10"),
            &who.token,
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "account activity query failed: {body}"
        );
        let entries = body["entries"].as_array().expect("entries array");
        assert_eq!(body["entry_count"].as_u64().unwrap(), 4);
        assert_eq!(entries.len(), 4);
        for (index, expected) in [
            json!({"effective_date":"2026-03-01","journal_number":"J_C","line_number":1,"debit":"12.5000","credit":"0.0000","currency":"USD","description":"c-line-1"}),
            json!({"effective_date":"2026-03-10","journal_number":"J_A","line_number":1,"debit":"100.0000","credit":"0.0000","currency":"MMK","description":"Journal line"}),
            json!({"effective_date":"2026-03-10","journal_number":"J_B","line_number":1,"debit":"15.0000","credit":"0.0000","currency":"MMK","description":"b-line-1"}),
            json!({"effective_date":"2026-03-10","journal_number":"J_B","line_number":3,"debit":"25.0000","credit":"0.0000","currency":"MMK","description":"b-line-3"}),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(entries[index]["journal_id"].as_str().is_some());
            let mut actual = entries[index].clone();
            actual.as_object_mut().expect("entry object").remove("journal_id");
            assert_eq!(actual, expected);
        }

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status2, body2) = send_json(&app, Method::GET, &uri, &who.token, None, None).await;
        assert_eq!(status2, StatusCode::OK);
        assert_eq!(body2["entry_count"].as_u64().unwrap(), 5);

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status3, body3) = send_json(
            &app,
            Method::GET,
            &format!("{uri}?from_date=2026-03-10&as_of=2026-03-01"),
            &who.token,
            None,
            None,
        )
        .await;
        assert_eq!(status3, StatusCode::OK);
        assert_eq!(body3["entries"].as_array().map(|a| a.len()), Some(0));
        assert_eq!(body3["entry_count"].as_u64().unwrap(), 0);

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status4, body4) = send_json(
            &app,
            Method::GET,
            &format!("{uri}?from_date=bad-date&as_of=2027-03-31"),
            &who.token,
            None,
            None,
        )
        .await;
        assert_eq!(status4, StatusCode::BAD_REQUEST);
        assert_eq!(body4["detail"], json!("date filters must use YYYY-MM-DD"));

        crate::auth::test_select_issuer(&who.issuer).await;
        let foreign_uri = format!("/api/v1/accounting/accounts/{}/activity", scope_b.cash_acct);
        let (status5, body5) =
            send_json(&app, Method::GET, &foreign_uri, &who.token, None, None).await;
        assert_eq!(status5, StatusCode::NOT_FOUND);
        assert_eq!(body5["detail"], json!("account not found"));

        who.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

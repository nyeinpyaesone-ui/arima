use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/finance/reports/posting-integrity", get(posting_integrity))
}

async fn posting_integrity(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match domain::authorize(&headers, &pool, "accounting.journals.read").await {
        Ok(value) => value,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant_detailed(&pool, principal.tenant_id).await {
        Ok(value) => value,
        Err((status, detail)) => return domain::error_response(status, detail),
    };
    if let Err(status) = domain::authorize_principal(&principal, "accounting.journals.read") {
        return domain::error_response(status, "authorization failed");
    }

    let checks = [
        (
            "sales_invoice",
            "SELECT i.id AS document_id,i.invoice_number AS document_number,i.currency,i.total_amount::text AS document_amount, \
             CASE WHEN i.posted_journal_id IS NULL OR j.id IS NULL THEN 'MISSING_JOURNAL' \
                  WHEN j.status<>'POSTED' THEN 'JOURNAL_NOT_POSTED' \
                  WHEN j.currency<>i.currency THEN 'CURRENCY_MISMATCH' \
                  WHEN COALESCE(x.debits,0)<>i.total_amount OR COALESCE(x.credits,0)<>i.total_amount THEN 'JOURNAL_AMOUNT_MISMATCH' END AS issue \
             FROM sales_invoices i LEFT JOIN journal_entries j ON j.tenant_id=i.tenant_id AND j.id=i.posted_journal_id \
             LEFT JOIN LATERAL (SELECT SUM(debit) AS debits,SUM(credit) AS credits FROM journal_lines WHERE tenant_id=i.tenant_id AND journal_id=i.posted_journal_id) x ON TRUE \
             WHERE i.tenant_id=$1 AND i.status='POSTED' AND (i.posted_journal_id IS NULL OR j.id IS NULL OR j.status<>'POSTED' OR j.currency<>i.currency OR COALESCE(x.debits,0)<>i.total_amount OR COALESCE(x.credits,0)<>i.total_amount)",
        ),
        (
            "supplier_invoice",
            "SELECT i.id AS document_id,i.invoice_number AS document_number,i.currency,i.total_amount::text AS document_amount, \
             CASE WHEN i.posted_journal_id IS NULL OR j.id IS NULL THEN 'MISSING_JOURNAL' \
                  WHEN j.status<>'POSTED' THEN 'JOURNAL_NOT_POSTED' \
                  WHEN j.currency<>i.currency THEN 'CURRENCY_MISMATCH' \
                  WHEN COALESCE(x.debits,0)<>i.total_amount OR COALESCE(x.credits,0)<>i.total_amount THEN 'JOURNAL_AMOUNT_MISMATCH' END AS issue \
             FROM supplier_invoices i LEFT JOIN journal_entries j ON j.tenant_id=i.tenant_id AND j.id=i.posted_journal_id \
             LEFT JOIN LATERAL (SELECT SUM(debit) AS debits,SUM(credit) AS credits FROM journal_lines WHERE tenant_id=i.tenant_id AND journal_id=i.posted_journal_id) x ON TRUE \
             WHERE i.tenant_id=$1 AND i.status='POSTED' AND (i.posted_journal_id IS NULL OR j.id IS NULL OR j.status<>'POSTED' OR j.currency<>i.currency OR COALESCE(x.debits,0)<>i.total_amount OR COALESCE(x.credits,0)<>i.total_amount)",
        ),
        (
            "customer_receipt",
            "SELECT r.id AS document_id,r.receipt_number AS document_number,r.currency,r.amount::text AS document_amount, \
             CASE WHEN r.posted_journal_id IS NULL OR j.id IS NULL THEN 'MISSING_JOURNAL' \
                  WHEN j.status<>'POSTED' THEN 'JOURNAL_NOT_POSTED' \
                  WHEN j.currency<>r.currency THEN 'CURRENCY_MISMATCH' \
                  WHEN COALESCE(x.debits,0)<>r.amount OR COALESCE(x.credits,0)<>r.amount THEN 'JOURNAL_AMOUNT_MISMATCH' \
                  WHEN COALESCE(a.allocated,0)<>r.amount THEN 'ALLOCATION_AMOUNT_MISMATCH' END AS issue \
             FROM customer_receipts r LEFT JOIN journal_entries j ON j.tenant_id=r.tenant_id AND j.id=r.posted_journal_id \
             LEFT JOIN LATERAL (SELECT SUM(debit) AS debits,SUM(credit) AS credits FROM journal_lines WHERE tenant_id=r.tenant_id AND journal_id=r.posted_journal_id) x ON TRUE \
             LEFT JOIN LATERAL (SELECT SUM(amount) AS allocated FROM customer_receipt_allocations WHERE tenant_id=r.tenant_id AND receipt_id=r.id) a ON TRUE \
             WHERE r.tenant_id=$1 AND r.status='POSTED' AND (r.posted_journal_id IS NULL OR j.id IS NULL OR j.status<>'POSTED' OR j.currency<>r.currency OR COALESCE(x.debits,0)<>r.amount OR COALESCE(x.credits,0)<>r.amount OR COALESCE(a.allocated,0)<>r.amount)",
        ),
        (
            "supplier_payment",
            "SELECT p.id AS document_id,p.payment_number AS document_number,p.currency,p.amount::text AS document_amount, \
             CASE WHEN p.posted_journal_id IS NULL OR j.id IS NULL THEN 'MISSING_JOURNAL' \
                  WHEN j.status<>'POSTED' THEN 'JOURNAL_NOT_POSTED' \
                  WHEN j.currency<>p.currency THEN 'CURRENCY_MISMATCH' \
                  WHEN COALESCE(x.debits,0)<>p.amount OR COALESCE(x.credits,0)<>p.amount THEN 'JOURNAL_AMOUNT_MISMATCH' \
                  WHEN COALESCE(a.allocated,0)<>p.amount THEN 'ALLOCATION_AMOUNT_MISMATCH' END AS issue \
             FROM supplier_payments p LEFT JOIN journal_entries j ON j.tenant_id=p.tenant_id AND j.id=p.posted_journal_id \
             LEFT JOIN LATERAL (SELECT SUM(debit) AS debits,SUM(credit) AS credits FROM journal_lines WHERE tenant_id=p.tenant_id AND journal_id=p.posted_journal_id) x ON TRUE \
             LEFT JOIN LATERAL (SELECT SUM(amount) AS allocated FROM supplier_payment_allocations WHERE tenant_id=p.tenant_id AND payment_id=p.id) a ON TRUE \
             WHERE p.tenant_id=$1 AND p.status='POSTED' AND (p.posted_journal_id IS NULL OR j.id IS NULL OR j.status<>'POSTED' OR j.currency<>p.currency OR COALESCE(x.debits,0)<>p.amount OR COALESCE(x.credits,0)<>p.amount OR COALESCE(a.allocated,0)<>p.amount)",
        ),
    ];

    let mut issues: Vec<Value> = Vec::new();
    for (document_type, sql) in checks {
        let rows = match sqlx::query(sql)
            .bind(principal.tenant_id)
            .fetch_all(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "posting integrity query failed",
                );
            }
        };
        issues.extend(rows.iter().map(|row| json!({
            "document_type": document_type,
            "document_id": row.get::<Uuid,_>("document_id"),
            "document_number": row.get::<String,_>("document_number"),
            "currency": row.get::<String,_>("currency"),
            "document_amount": row.get::<String,_>("document_amount"),
            "issue": row.get::<Option<String>,_>("issue").unwrap_or_else(|| "UNKNOWN".to_owned())
        })));
    }
    Json(json!({
        "checked_document_types": ["sales_invoice","supplier_invoice","customer_receipt","supplier_payment"],
        "issue_count": issues.len(),
        "healthy": issues.is_empty(),
        "issues": issues
    })).into_response()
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
        customer: Uuid,
        supplier: Uuid,
        debit_acct: Uuid,
        credit_acct: Uuid,
    }

    struct JournalSpec<'a> {
        number: &'a str,
        currency: &'a str,
        date: &'a str,
        status: &'a str,
        amount: &'a str,
    }

    struct InvoiceDoc<'a> {
        number: &'a str,
        currency: &'a str,
        subtotal: &'a str,
        tax: &'a str,
        journal: Option<Uuid>,
        posted: bool,
    }

    struct CashDoc<'a> {
        number: &'a str,
        currency: &'a str,
        amount: &'a str,
        journal: Option<Uuid>,
        posted: bool,
    }

    async fn seed_account(
        admin: &PgPool,
        tenant: Uuid,
        code: &str,
        account_type: &str,
        normal_balance: &str,
    ) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance) \
             VALUES($1,$2,$3,$3,$4,$5) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(code)
        .bind(account_type)
        .bind(normal_balance)
        .fetch_one(admin)
        .await
        .expect("seed integrity account")
    }

    async fn seed_scope(admin: &PgPool, tenant: Uuid, user: Uuid) -> Scope {
        let period = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on,status) \
             VALUES($1,$2,'FY2027','2027-01-01','2027-12-31','OPEN') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed integrity period");
        let customer = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,'CUST-I','Integrity Customer') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed integrity customer");
        let supplier = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,'SUP-I','Integrity Supplier') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed integrity supplier");
        let debit_acct = seed_account(admin, tenant, "1000", "ASSET", "DEBIT").await;
        let credit_acct = seed_account(admin, tenant, "2000", "LIABILITY", "CREDIT").await;
        Scope {
            tenant,
            user,
            period,
            customer,
            supplier,
            debit_acct,
            credit_acct,
        }
    }

    async fn seed_journal(admin: &PgPool, scope: &Scope, spec: &JournalSpec<'_>) -> Uuid {
        let id = Uuid::new_v4();
        let mut tx = admin.begin().await.expect("begin journal seed tx");
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .expect("disable triggers for posted journal fixture");
        sqlx::query(
            "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency,status,posted_at) \
             VALUES($1,$2,$3,$4,$5,$6::date,'Integrity journal',$7,$8,CASE WHEN $8='POSTED' THEN now() ELSE NULL END)",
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
            for (line_number, account, debit, credit) in [
                (1, scope.debit_acct, spec.amount, "0"),
                (2, scope.credit_acct, "0", spec.amount),
            ] {
                sqlx::query(
                    "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) \
                     VALUES($1,$2,$3,$4,$5,'Integrity line',$6::numeric,$7::numeric)",
                )
                .bind(Uuid::new_v4())
                .bind(scope.tenant)
                .bind(id)
                .bind(account)
                .bind(line_number)
                .bind(debit)
                .bind(credit)
                .execute(&mut *tx)
                .await
                .expect("insert journal line");
            }
        }
        tx.commit().await.expect("commit valid journal fixture");
        id
    }

    async fn set_replica_mode(tx: &mut Transaction<'_, Postgres>) {
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut **tx)
            .await
            .expect("enable replica mode for fault injection");
    }

    async fn insert_sales_doc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        doc: &InvoiceDoc<'_>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let status = if doc.posted { "POSTED" } else { "DRAFT" };
        sqlx::query(
            "INSERT INTO sales_invoices(id,tenant_id,customer_id,invoice_number,currency,subtotal,tax_amount,total_amount,status,posted_journal_id,created_by) \
             VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$6::numeric+$7::numeric,$8,$9,$10)",
        )
        .bind(id)
        .bind(scope.tenant)
        .bind(scope.customer)
        .bind(doc.number)
        .bind(doc.currency)
        .bind(doc.subtotal)
        .bind(doc.tax)
        .bind(status)
        .bind(doc.journal)
        .bind(scope.user)
        .execute(&mut **tx)
        .await
        .expect("insert sales doc fixture");
        id
    }

    async fn insert_supplier_doc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        doc: &InvoiceDoc<'_>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let status = if doc.posted { "POSTED" } else { "DRAFT" };
        sqlx::query(
            "INSERT INTO supplier_invoices(id,tenant_id,supplier_id,invoice_number,currency,subtotal,tax_amount,total_amount,status,posted_journal_id,created_by) \
             VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$6::numeric+$7::numeric,$8,$9,$10)",
        )
        .bind(id)
        .bind(scope.tenant)
        .bind(scope.supplier)
        .bind(doc.number)
        .bind(doc.currency)
        .bind(doc.subtotal)
        .bind(doc.tax)
        .bind(status)
        .bind(doc.journal)
        .bind(scope.user)
        .execute(&mut **tx)
        .await
        .expect("insert supplier doc fixture");
        id
    }

    async fn insert_receipt_doc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        doc: &CashDoc<'_>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let status = if doc.posted { "POSTED" } else { "DRAFT" };
        sqlx::query(
            "INSERT INTO customer_receipts(id,tenant_id,customer_id,receipt_number,currency,amount,received_on,status,posted_journal_id,created_by) \
             VALUES($1,$2,$3,$4,$5,$6::numeric,'2027-03-10',$7,$8,$9)",
        )
        .bind(id)
        .bind(scope.tenant)
        .bind(scope.customer)
        .bind(doc.number)
        .bind(doc.currency)
        .bind(doc.amount)
        .bind(status)
        .bind(doc.journal)
        .bind(scope.user)
        .execute(&mut **tx)
        .await
        .expect("insert receipt doc fixture");
        id
    }

    async fn insert_payment_doc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        doc: &CashDoc<'_>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let status = if doc.posted { "POSTED" } else { "DRAFT" };
        sqlx::query(
            "INSERT INTO supplier_payments(id,tenant_id,supplier_id,payment_number,currency,amount,paid_on,status,posted_journal_id,created_by) \
             VALUES($1,$2,$3,$4,$5,$6::numeric,'2027-03-10',$7,$8,$9)",
        )
        .bind(id)
        .bind(scope.tenant)
        .bind(scope.supplier)
        .bind(doc.number)
        .bind(doc.currency)
        .bind(doc.amount)
        .bind(status)
        .bind(doc.journal)
        .bind(scope.user)
        .execute(&mut **tx)
        .await
        .expect("insert payment doc fixture");
        id
    }

    async fn insert_receipt_alloc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        receipt_id: Uuid,
        invoice_id: Uuid,
        amount: &str,
    ) {
        sqlx::query(
            "INSERT INTO customer_receipt_allocations(id,tenant_id,receipt_id,invoice_id,amount) \
             VALUES($1,$2,$3,$4,$5::numeric)",
        )
        .bind(Uuid::new_v4())
        .bind(scope.tenant)
        .bind(receipt_id)
        .bind(invoice_id)
        .bind(amount)
        .execute(&mut **tx)
        .await
        .expect("insert receipt allocation");
    }

    async fn insert_payment_alloc(
        tx: &mut Transaction<'_, Postgres>,
        scope: &Scope,
        payment_id: Uuid,
        invoice_id: Uuid,
        amount: &str,
    ) {
        sqlx::query(
            "INSERT INTO supplier_payment_allocations(id,tenant_id,payment_id,invoice_id,amount) \
             VALUES($1,$2,$3,$4,$5::numeric)",
        )
        .bind(Uuid::new_v4())
        .bind(scope.tenant)
        .bind(payment_id)
        .bind(invoice_id)
        .bind(amount)
        .execute(&mut **tx)
        .await
        .expect("insert payment allocation");
    }

    #[tokio::test]
    async fn posting_integrity_reports_healthy_only_when_all_posted_documents_reconcile() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "int-ok", &["accounting.journals.read"]).await;
        let neighbor = seed_identity(&admin, "int-neighbor", &["accounting.journals.read"]).await;
        let denied = seed_identity(&admin, "int-denied", &[]).await;
        let scope = seed_scope(&admin, who.tenant, who.user).await;
        let neighbor_scope = seed_scope(&admin, neighbor.tenant, neighbor.user).await;

        let j_si = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-OK-SI",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "250.50",
            },
        )
        .await;
        let j_pi = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-OK-PI",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "300",
            },
        )
        .await;
        let j_rc = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-OK-RC",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "250.50",
            },
        )
        .await;
        let j_pm = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-OK-PM",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "120",
            },
        )
        .await;

        let mut tx = admin.begin().await.expect("begin healthy fixture tx");
        set_replica_mode(&mut tx).await;
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-OK-INT",
                currency: "MMK",
                subtotal: "200",
                tax: "50.50",
                journal: Some(j_si),
                posted: true,
            },
        )
        .await;
        insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-OK-INT",
                currency: "MMK",
                subtotal: "300",
                tax: "0",
                journal: Some(j_pi),
                posted: true,
            },
        )
        .await;
        let draft_si_1 = insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-DRAFT-T1",
                currency: "MMK",
                subtotal: "500",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;
        let draft_si_2 = insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-DRAFT-T2",
                currency: "MMK",
                subtotal: "500",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;
        let draft_pi_1 = insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-DRAFT-T1",
                currency: "MMK",
                subtotal: "500",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;
        let draft_pi_2 = insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-DRAFT-T2",
                currency: "MMK",
                subtotal: "500",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;
        let rc_ok = insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-OK-INT",
                currency: "MMK",
                amount: "250.50",
                journal: Some(j_rc),
                posted: true,
            },
        )
        .await;
        // Split across two allocations so SUM(amount), not a single row, must match.
        insert_receipt_alloc(&mut tx, &scope, rc_ok, draft_si_1, "100.25").await;
        insert_receipt_alloc(&mut tx, &scope, rc_ok, draft_si_2, "150.25").await;
        let pm_ok = insert_payment_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "PM-OK-INT",
                currency: "MMK",
                amount: "120",
                journal: Some(j_pm),
                posted: true,
            },
        )
        .await;
        insert_payment_alloc(&mut tx, &scope, pm_ok, draft_pi_1, "50").await;
        insert_payment_alloc(&mut tx, &scope, pm_ok, draft_pi_2, "70").await;
        // DRAFT documents with no journal are outside integrity scope.
        insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-DRAFT-INT",
                currency: "MMK",
                amount: "80",
                journal: None,
                posted: false,
            },
        )
        .await;
        // Neighbor tenant's broken POSTED document must never leak into `who`'s report.
        insert_sales_doc(
            &mut tx,
            &neighbor_scope,
            &InvoiceDoc {
                number: "N-SI-BROKEN",
                currency: "MMK",
                subtotal: "999",
                tax: "0",
                journal: None,
                posted: true,
            },
        )
        .await;
        tx.commit().await.expect("commit healthy fixture tx");

        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });
        let uri = "/api/v1/finance/reports/posting-integrity";

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status, body) = send_json(&app, Method::GET, uri, &who.token, None, None).await;
        assert_eq!(status, StatusCode::OK, "integrity query failed: {body}");
        assert_eq!(
            body,
            json!({
                "checked_document_types": ["sales_invoice","supplier_invoice","customer_receipt","supplier_payment"],
                "issue_count": 0,
                "healthy": true,
                "issues": []
            })
        );

        crate::auth::test_select_issuer(&neighbor.issuer).await;
        let (status, neighbor_body) =
            send_json(&app, Method::GET, uri, &neighbor.token, None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(neighbor_body["healthy"], json!(false));
        assert_eq!(neighbor_body["issue_count"], json!(1));
        assert_eq!(neighbor_body["issues"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            neighbor_body["issues"][0]["document_number"],
            json!("N-SI-BROKEN")
        );
        assert_eq!(
            neighbor_body["issues"][0]["issue"],
            json!("MISSING_JOURNAL")
        );

        crate::auth::test_select_issuer(&denied.issuer).await;
        let (status, denied_body) =
            send_json(&app, Method::GET, uri, &denied.token, None, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(denied_body["detail"], json!("authorization failed"));

        who.finish().await;
        neighbor.finish().await;
        denied.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_flags_each_issue_class_once_and_respects_tenant_isolation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "int-all", &["accounting.journals.read"]).await;
        let other = seed_identity(&admin, "int-other", &["accounting.journals.read"]).await;
        let scope = seed_scope(&admin, who.tenant, who.user).await;
        let other_scope = seed_scope(&admin, other.tenant, other.user).await;

        let j_draft_usd = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-DR-USD",
                currency: "USD",
                date: "2027-03-10",
                status: "DRAFT",
                amount: "0",
            },
        )
        .await;
        let j_draft_mmk = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-DR-MMK",
                currency: "MMK",
                date: "2027-03-10",
                status: "DRAFT",
                amount: "0",
            },
        )
        .await;
        let j_usd_80 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-USD-80",
                currency: "USD",
                date: "2027-03-10",
                status: "POSTED",
                amount: "80",
            },
        )
        .await;
        let j_mmk_80 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-MMK-80",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "80",
            },
        )
        .await;
        let j_mmk_190_25 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-MMK-19025",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "190.25",
            },
        )
        .await;
        let j_rc_100 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-RC-100",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "100",
            },
        )
        .await;
        let j_rc_80 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-RC-80",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "80",
            },
        )
        .await;
        let j_rc_usd_75_50 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-RC-USD-75",
                currency: "USD",
                date: "2027-03-10",
                status: "POSTED",
                amount: "75.50",
            },
        )
        .await;
        let j_pm_250 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-PM-250",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "250",
            },
        )
        .await;
        let j_rc_ok_50 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-RC-OK50",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "50",
            },
        )
        .await;
        let j_pm_ok_40 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-PM-OK40",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "40",
            },
        )
        .await;
        let j_si_ok_120 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-SI-OK120",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "120",
            },
        )
        .await;
        let j_pi_ok_80 = seed_journal(
            &admin,
            &scope,
            &JournalSpec {
                number: "IJ-PI-OK80",
                currency: "MMK",
                date: "2027-03-10",
                status: "POSTED",
                amount: "80",
            },
        )
        .await;

        let mut tx = admin.begin().await.expect("begin fault fixture tx");
        set_replica_mode(&mut tx).await;

        // Reference DRAFT invoices used as FK targets for allocations (never reported).
        let draft_sales_target = insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-DRAFT-TARGET",
                currency: "MMK",
                subtotal: "1000",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;
        let draft_sup_target = insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-DRAFT-TARGET",
                currency: "MMK",
                subtotal: "1000",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;

        // Sales invoice anomalies.
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-MISSING",
                currency: "MMK",
                subtotal: "100",
                tax: "0",
                journal: None,
                posted: true,
            },
        )
        .await;
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-NOTPOST",
                currency: "MMK",
                subtotal: "90",
                tax: "10",
                journal: Some(j_draft_usd),
                posted: true,
            },
        )
        .await;
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-CURR",
                currency: "MMK",
                subtotal: "60",
                tax: "40",
                journal: Some(j_usd_80),
                posted: true,
            },
        )
        .await;
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-AMT",
                currency: "MMK",
                subtotal: "100",
                tax: "0",
                journal: Some(j_mmk_80),
                posted: true,
            },
        )
        .await;

        // Supplier invoice anomalies.
        insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-MISSING",
                currency: "MMK",
                subtotal: "50",
                tax: "5.25",
                journal: None,
                posted: true,
            },
        )
        .await;
        insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-AMT",
                currency: "MMK",
                subtotal: "180",
                tax: "20",
                journal: Some(j_mmk_190_25),
                posted: true,
            },
        )
        .await;

        // Customer receipt anomalies.
        let rc_alloc = insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-ALLOC",
                currency: "MMK",
                amount: "100",
                journal: Some(j_rc_100),
                posted: true,
            },
        )
        .await;
        insert_receipt_alloc(&mut tx, &scope, rc_alloc, draft_sales_target, "40").await;

        let rc_amt = insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-AMT",
                currency: "MMK",
                amount: "100",
                journal: Some(j_rc_80),
                posted: true,
            },
        )
        .await;
        insert_receipt_alloc(&mut tx, &scope, rc_amt, draft_sales_target, "30").await;

        insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-NOALLOC",
                currency: "USD",
                amount: "75.50",
                journal: Some(j_rc_usd_75_50),
                posted: true,
            },
        )
        .await;

        // Supplier payment anomalies.
        let pm_alloc = insert_payment_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "PM-ALLOC",
                currency: "MMK",
                amount: "250",
                journal: Some(j_pm_250),
                posted: true,
            },
        )
        .await;
        insert_payment_alloc(&mut tx, &scope, pm_alloc, draft_sup_target, "100").await;

        insert_payment_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "PM-MISSING",
                currency: "MMK",
                amount: "60",
                journal: None,
                posted: true,
            },
        )
        .await;

        insert_payment_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "PM-NOTPOST",
                currency: "MMK",
                amount: "45",
                journal: Some(j_draft_mmk),
                posted: true,
            },
        )
        .await;

        // Healthy POSTED siblings in every table (must be filtered out).
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-OK",
                currency: "MMK",
                subtotal: "100",
                tax: "20",
                journal: Some(j_si_ok_120),
                posted: true,
            },
        )
        .await;
        insert_supplier_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "PI-OK",
                currency: "MMK",
                subtotal: "80",
                tax: "0",
                journal: Some(j_pi_ok_80),
                posted: true,
            },
        )
        .await;
        let rc_ok = insert_receipt_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "RC-OK",
                currency: "MMK",
                amount: "50",
                journal: Some(j_rc_ok_50),
                posted: true,
            },
        )
        .await;
        insert_receipt_alloc(&mut tx, &scope, rc_ok, draft_sales_target, "50").await;
        let pm_ok = insert_payment_doc(
            &mut tx,
            &scope,
            &CashDoc {
                number: "PM-OK",
                currency: "MMK",
                amount: "40",
                journal: Some(j_pm_ok_40),
                posted: true,
            },
        )
        .await;
        insert_payment_alloc(&mut tx, &scope, pm_ok, draft_sup_target, "40").await;

        // DRAFT broken-looking invoice (must not be reported).
        insert_sales_doc(
            &mut tx,
            &scope,
            &InvoiceDoc {
                number: "SI-DRAFT-BROKEN",
                currency: "MMK",
                subtotal: "500",
                tax: "0",
                journal: None,
                posted: false,
            },
        )
        .await;

        // Tenant B's own broken document.
        let other_doc = insert_sales_doc(
            &mut tx,
            &other_scope,
            &InvoiceDoc {
                number: "SI-B-ONLY",
                currency: "USD",
                subtotal: "777",
                tax: "0",
                journal: None,
                posted: true,
            },
        )
        .await;

        tx.commit().await.expect("commit fault fixture tx");

        // Recover the generated ids for documents whose return value was not bound above.
        let id_by_number: std::collections::HashMap<String, Uuid> =
            sqlx::query_as::<_, (String, Uuid)>(
                "SELECT invoice_number, id FROM sales_invoices WHERE tenant_id=$1 \
             UNION ALL SELECT invoice_number, id FROM supplier_invoices WHERE tenant_id=$1 \
             UNION ALL SELECT receipt_number, id FROM customer_receipts WHERE tenant_id=$1 \
             UNION ALL SELECT payment_number, id FROM supplier_payments WHERE tenant_id=$1",
            )
            .bind(who.tenant)
            .fetch_all(&admin)
            .await
            .expect("load seeded document ids")
            .into_iter()
            .collect();
        let doc_id = |number: &str| -> Uuid {
            *id_by_number
                .get(number)
                .unwrap_or_else(|| panic!("missing seeded document {number}"))
        };

        let mut expected = vec![
            json!({"document_type":"sales_invoice","document_id":doc_id("SI-MISSING"),"document_number":"SI-MISSING","currency":"MMK","document_amount":"100.0000","issue":"MISSING_JOURNAL"}),
            json!({"document_type":"sales_invoice","document_id":doc_id("SI-NOTPOST"),"document_number":"SI-NOTPOST","currency":"MMK","document_amount":"100.0000","issue":"JOURNAL_NOT_POSTED"}),
            json!({"document_type":"sales_invoice","document_id":doc_id("SI-CURR"),"document_number":"SI-CURR","currency":"MMK","document_amount":"100.0000","issue":"CURRENCY_MISMATCH"}),
            json!({"document_type":"sales_invoice","document_id":doc_id("SI-AMT"),"document_number":"SI-AMT","currency":"MMK","document_amount":"100.0000","issue":"JOURNAL_AMOUNT_MISMATCH"}),
            json!({"document_type":"supplier_invoice","document_id":doc_id("PI-MISSING"),"document_number":"PI-MISSING","currency":"MMK","document_amount":"55.2500","issue":"MISSING_JOURNAL"}),
            json!({"document_type":"supplier_invoice","document_id":doc_id("PI-AMT"),"document_number":"PI-AMT","currency":"MMK","document_amount":"200.0000","issue":"JOURNAL_AMOUNT_MISMATCH"}),
            json!({"document_type":"customer_receipt","document_id":doc_id("RC-ALLOC"),"document_number":"RC-ALLOC","currency":"MMK","document_amount":"100.0000","issue":"ALLOCATION_AMOUNT_MISMATCH"}),
            json!({"document_type":"customer_receipt","document_id":doc_id("RC-AMT"),"document_number":"RC-AMT","currency":"MMK","document_amount":"100.0000","issue":"JOURNAL_AMOUNT_MISMATCH"}),
            json!({"document_type":"customer_receipt","document_id":doc_id("RC-NOALLOC"),"document_number":"RC-NOALLOC","currency":"USD","document_amount":"75.5000","issue":"ALLOCATION_AMOUNT_MISMATCH"}),
            json!({"document_type":"supplier_payment","document_id":doc_id("PM-ALLOC"),"document_number":"PM-ALLOC","currency":"MMK","document_amount":"250.0000","issue":"ALLOCATION_AMOUNT_MISMATCH"}),
            json!({"document_type":"supplier_payment","document_id":doc_id("PM-MISSING"),"document_number":"PM-MISSING","currency":"MMK","document_amount":"60.0000","issue":"MISSING_JOURNAL"}),
            json!({"document_type":"supplier_payment","document_id":doc_id("PM-NOTPOST"),"document_number":"PM-NOTPOST","currency":"MMK","document_amount":"45.0000","issue":"JOURNAL_NOT_POSTED"}),
        ];

        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });
        let uri = "/api/v1/finance/reports/posting-integrity";

        crate::auth::test_select_issuer(&who.issuer).await;
        let (status, body) = send_json(&app, Method::GET, uri, &who.token, None, None).await;
        assert_eq!(status, StatusCode::OK, "integrity query failed: {body}");
        assert_eq!(
            body["checked_document_types"],
            json!([
                "sales_invoice",
                "supplier_invoice",
                "customer_receipt",
                "supplier_payment"
            ])
        );
        assert_eq!(body["healthy"], json!(false));
        assert_eq!(body["issue_count"], json!(12));
        let mut actual_issues = body["issues"].as_array().expect("issues array").clone();
        let sort_key = |v: &Value| v["document_number"].as_str().unwrap_or("").to_owned();
        actual_issues.sort_by_key(sort_key);
        expected.sort_by_key(sort_key);
        assert_eq!(actual_issues, expected);
        assert!(!body.to_string().contains("SI-B-ONLY"));

        crate::auth::test_select_issuer(&other.issuer).await;
        let (status, other_body) =
            send_json(&app, Method::GET, uri, &other.token, None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            other_body,
            json!({
                "checked_document_types": ["sales_invoice","supplier_invoice","customer_receipt","supplier_payment"],
                "issue_count": 1,
                "healthy": false,
                "issues": [{
                    "document_type": "sales_invoice",
                    "document_id": other_doc,
                    "document_number": "SI-B-ONLY",
                    "currency": "USD",
                    "document_amount": "777.0000",
                    "issue": "MISSING_JOURNAL"
                }]
            })
        );

        who.finish().await;
        other.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

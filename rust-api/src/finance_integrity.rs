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
    use crate::test_support::{
        connect_pools, force_post_financial_document, post_financial_document,
        seed_accounting_period, seed_customer, seed_customer_receipt,
        seed_customer_receipt_allocation, seed_identity, seed_journal_entry, seed_ledger_account,
        seed_sales_invoice, seed_supplier, seed_supplier_invoice, seed_supplier_payment,
        seed_supplier_payment_allocation, send_json,
    };
    use axum::http::StatusCode;
    use axum::{Router, http::Method};
    use serde_json::json;
    use sqlx::PgPool;
    use uuid::Uuid;

    fn integrity_app(runtime: PgPool) -> Router {
        Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime),
            ..AppState::default()
        })
    }

    #[tokio::test]
    async fn posting_integrity_healthy_when_all_documents_match() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity =
            seed_identity(&admin, "integrity-healthy", &["accounting.journals.read"]).await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let ledger = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let equity = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let supplier = seed_supplier(&admin, tenant, "SUPP-001", "Supplier One").await;

        let journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-001",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        post_financial_document(&admin, tenant, "sales_invoices", invoice, journal).await;

        let supplier_invoice = seed_supplier_invoice(
            &admin,
            tenant,
            user,
            supplier,
            "INV-P-001",
            "USD",
            "1000.0000",
        )
        .await;
        let journal_p = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-002",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "0.0000", "1000.0000"),
                (equity, Uuid::new_v4(), "1000.0000", "0.0000"),
            ],
        )
        .await;
        post_financial_document(
            &admin,
            tenant,
            "supplier_invoices",
            supplier_invoice,
            journal_p,
        )
        .await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            customer,
            "RCPT-001",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        seed_customer_receipt_allocation(&admin, tenant, receipt, invoice, "1000.0000").await;
        let journal_r = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-003",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        post_financial_document(&admin, tenant, "customer_receipts", receipt, journal_r).await;

        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            supplier,
            "PAY-001",
            "USD",
            "1000.0000",
            "2026-12-15",
            "APPROVED",
        )
        .await;
        seed_supplier_payment_allocation(&admin, tenant, payment, supplier_invoice, "1000.0000")
            .await;
        let journal_s = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-004",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "0.0000", "1000.0000"),
                (equity, Uuid::new_v4(), "1000.0000", "0.0000"),
            ],
        )
        .await;
        post_financial_document(&admin, tenant, "supplier_payments", payment, journal_s).await;

        let (status, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(response["healthy"], json!(true));
        assert_eq!(response["issue_count"], 0);
        assert!(
            response["issues"]
                .as_array()
                .expect("issues must be an array")
                .is_empty()
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_detects_missing_journal() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "integrity-missing-journal",
            &["accounting.journals.read"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        // deliberately left without a posted_journal_id
        force_post_financial_document(&admin, tenant, "sales_invoices", invoice, None).await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "sales_invoice");
        assert_eq!(issue["document_id"], json!(invoice));
        assert_eq!(issue["issue"], "MISSING_JOURNAL");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_detects_journal_not_posted() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "integrity-journal-not-posted",
            &["accounting.journals.read"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let ledger = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let equity = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-001",
            "2026-12-15",
            "USD",
            "DRAFT",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        force_post_financial_document(&admin, tenant, "sales_invoices", invoice, Some(journal))
            .await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "sales_invoice");
        assert_eq!(issue["document_id"], json!(invoice));
        assert_eq!(issue["issue"], "JOURNAL_NOT_POSTED");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_detects_currency_mismatch() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "integrity-currency-mismatch",
            &["accounting.journals.read"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let ledger = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let equity = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-001",
            "2026-12-15",
            "EUR",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        force_post_financial_document(&admin, tenant, "sales_invoices", invoice, Some(journal))
            .await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "sales_invoice");
        assert_eq!(issue["document_id"], json!(invoice));
        assert_eq!(issue["issue"], "CURRENCY_MISMATCH");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_detects_journal_amount_mismatch() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "integrity-amount-mismatch",
            &["accounting.journals.read"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let ledger = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let equity = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-001",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "500.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "500.0000"),
            ],
        )
        .await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        post_financial_document(&admin, tenant, "sales_invoices", invoice, journal).await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "sales_invoice");
        assert_eq!(issue["document_id"], json!(invoice));
        assert_eq!(issue["issue"], "JOURNAL_AMOUNT_MISMATCH");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_detects_allocation_amount_mismatch() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "integrity-allocation-mismatch",
            &["accounting.journals.read"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let ledger = seed_ledger_account(&admin, tenant, "1100", "ASSET").await;
        let equity = seed_ledger_account(&admin, tenant, "3000", "EQUITY").await;
        let period = seed_accounting_period(
            &admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-001",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        let invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        post_financial_document(&admin, tenant, "sales_invoices", invoice, journal).await;
        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            customer,
            "RCPT-001",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        seed_customer_receipt_allocation(&admin, tenant, receipt, invoice, "600.0000").await;
        let receipt_journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            period,
            "JNL-002",
            "2026-12-15",
            "USD",
            "POSTED",
            &[
                (ledger, Uuid::new_v4(), "1000.0000", "0.0000"),
                (equity, Uuid::new_v4(), "0.0000", "1000.0000"),
            ],
        )
        .await;
        post_financial_document(
            &admin,
            tenant,
            "customer_receipts",
            receipt,
            receipt_journal,
        )
        .await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "customer_receipt");
        assert_eq!(issue["document_id"], json!(receipt));
        assert_eq!(issue["issue"], "ALLOCATION_AMOUNT_MISMATCH");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn posting_integrity_checks_only_calling_tenant() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity =
            seed_identity(&admin, "integrity-caller", &["accounting.journals.read"]).await;
        let other = seed_identity(&admin, "integrity-other", &[]).await;
        crate::auth::test_select_issuer(&identity.issuer).await;
        let tenant = identity.tenant;
        let other_tenant = other.tenant;
        let user = identity.user;
        let other_user = other.user;
        let token = identity.token.clone();

        let customer = seed_customer(&admin, tenant, "CUST-001", "Customer One").await;
        let caller_invoice = seed_sales_invoice(
            &admin,
            tenant,
            user,
            customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;
        // deliberately left without a posted_journal_id
        force_post_financial_document(&admin, tenant, "sales_invoices", caller_invoice, None).await;

        let other_customer = seed_customer(&admin, other_tenant, "CUST-002", "Customer Two").await;
        let _other_invoice = seed_sales_invoice(
            &admin,
            other_tenant,
            other_user,
            other_customer,
            "INV-002",
            "USD",
            "1000.0000",
        )
        .await;
        // other tenant's document with the same defect must not appear in the caller's report
        force_post_financial_document(&admin, other_tenant, "sales_invoices", _other_invoice, None)
            .await;

        let (_, response) = send_json(
            &integrity_app(runtime.clone()),
            Method::GET,
            "/finance/reports/posting-integrity",
            &token,
            None,
            None,
        )
        .await;

        assert_eq!(response["issue_count"], 1);
        assert_eq!(response["healthy"], json!(false));
        let issue = &response["issues"][0];
        assert_eq!(issue["document_type"], "sales_invoice");
        assert_eq!(issue["document_id"], json!(caller_invoice));
        assert_eq!(issue["issue"], "MISSING_JOURNAL");

        // `other` only seeds a second tenant; its token is never verified, so its
        // one-shot JWKS server must not be awaited.
        other.server.abort();
        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

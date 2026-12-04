use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{AppState, domain};

fn error(status: StatusCode, detail: &'static str) -> Response {
    (status, Json(json!({ "detail": detail }))).into_response()
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/finance/reports/posting-integrity", get(posting_integrity))
}

async fn posting_integrity(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "accounting.journals.read").await {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let mut tx = match pool.begin().await {
        Ok(value) => value,
        Err(_) => return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    };
    if domain::set_tenant(&mut tx, principal.tenant_id)
        .await
        .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "tenant context unavailable",
        );
    }
    if let Err(status) =
        domain::authorize_in_transaction(&headers, &mut tx, "accounting.journals.read").await
    {
        return error(status, "authorization failed");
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
                return error(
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

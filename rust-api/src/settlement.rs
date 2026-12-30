use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

use crate::validation::positive_decimal;

#[derive(Debug, Deserialize)]
struct Allocation {
    invoice_id: Uuid,
    amount: String,
}

#[derive(Debug, Deserialize)]
struct SettlementInput {
    bank_account_id: Uuid,
    control_account_id: Uuid,
    period_id: Uuid,
    allocations: Vec<Allocation>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/finance/customer-receipts/{receipt_id}/post",
            post(post_customer_receipt),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/post",
            post(post_supplier_payment),
        )
}

async fn post_customer_receipt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<SettlementInput>,
) -> Response {
    post_settlement(state, headers, id, input, true).await
}

async fn post_supplier_payment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<SettlementInput>,
) -> Response {
    post_settlement(state, headers, id, input, false).await
}

// `approval_status` is an AP-only control: it exists on supplier_payments (0035) but not on
// customer_receipts, so selecting it unconditionally made every receipt posting fail with 42703.
fn settlement_header_sql(table: &str, party_col: &str, date_col: &str, receipt: bool) -> String {
    let approval_col = if receipt { "" } else { ",approval_status" };
    format!(
        "SELECT {party_col} AS party_id,currency,amount::text,status{approval_col},{date_col}::text AS effective_date,posted_journal_id FROM {table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )
}

async fn post_settlement(
    state: AppState,
    headers: HeaderMap,
    document_id: Uuid,
    mut input: SettlementInput,
    receipt: bool,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let (
        table,
        party_col,
        date_col,
        alloc_table,
        alloc_doc_col,
        invoice_table,
        invoice_party_col,
        permission,
        entity,
    ) = if receipt {
        (
            "customer_receipts",
            "customer_id",
            "received_on",
            "customer_receipt_allocations",
            "receipt_id",
            "sales_invoices",
            "customer_id",
            "finance.customer_receipts.post",
            "customer_receipt",
        )
    } else {
        (
            "supplier_payments",
            "supplier_id",
            "paid_on",
            "supplier_payment_allocations",
            "payment_id",
            "supplier_invoices",
            "supplier_id",
            "finance.supplier_payments.post",
            "supplier_payment",
        )
    };
    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.allocations.is_empty()
        || input.allocations.len() > 500
        || input
            .allocations
            .iter()
            .any(|allocation| !positive_decimal(&allocation.amount))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "one to 500 positive decimal allocations are required",
        );
    }
    let mut seen = HashSet::new();
    if input.allocations.iter().any(|a| !seen.insert(a.invoice_id)) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "duplicate invoice allocations are not allowed",
        );
    }
    input.allocations.sort_by_key(|a| a.invoice_id);

    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return domain::error_response(status, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&principal, permission) {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({
        "operation": "post_settlement",
        "kind": entity,
        "document_id": document_id,
        "bank_account_id": input.bank_account_id,
        "control_account_id": input.control_account_id,
        "period_id": input.period_id,
        "allocations": input.allocations.iter().map(|a| json!({"invoice_id":a.invoice_id,"amount":a.amount})).collect::<Vec<_>>()
    });
    let idempotency_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };

    let header_sql = settlement_header_sql(table, party_col, date_col, receipt);
    let header = sqlx::query(sqlx::AssertSqlSafe(header_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(document_id)
        .fetch_optional(&mut *tx)
        .await;
    let header = match header {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "settlement document not found");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "settlement document unavailable",
            );
        }
    };
    if header.get::<String, _>("status") != "DRAFT"
        || header
            .try_get::<Option<Uuid>, _>("posted_journal_id")
            .ok()
            .flatten()
            .is_some()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only an unposted draft settlement can be posted",
        );
    }
    let party: Uuid = header.get("party_id");
    let currency: String = header.get("currency");
    let total: String = header.get("amount");
    let effective_date: String = header.get("effective_date");

    // AP payment control: a supplier payment must be approved before posting (or be
    // auto-approvable below the configured threshold). Other settlement kinds are unaffected.
    if table == "supplier_payments" {
        let approval_status: String = header.get("approval_status");
        if approval_status != "APPROVED" {
            if approval_status == "HELD" {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "payment is on hold and cannot be posted",
                );
            }
            if approval_status == "REJECTED" {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "payment was rejected and cannot be posted",
                );
            }
            // PENDING: auto-approve only when no active rule requires approval for this amount.
            let auto_approvable = sqlx::query_scalar::<_, bool>(
                "SELECT NOT EXISTS(SELECT 1 FROM ap_payment_approval_rules
                                  WHERE tenant_id=$1 AND is_active=true
                                    AND min_amount <= $2::numeric AND max_amount >= $2::numeric
                                    AND NOT auto_approve)",
            )
            .bind(principal.tenant_id)
            .bind(&total)
            .fetch_one(&mut *tx)
            .await;
            if !matches!(auto_approvable, Ok(true)) {
                return domain::error_response(
                    StatusCode::FORBIDDEN,
                    "payment requires approval before posting",
                );
            }
        }
    }

    let allocation_amounts: Vec<String> =
        input.allocations.iter().map(|a| a.amount.clone()).collect();
    let sum = sqlx::query_scalar::<_, bool>(
        "SELECT COALESCE(SUM(amount::numeric),0) = $1::numeric AND bool_and(amount::numeric > 0) FROM unnest($2::text[]) AS amounts(amount)"
    )
        .bind(&total)
        .bind(&allocation_amounts)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(sum, Ok(true)) {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "allocations must be positive and total exactly the settlement amount",
        );
    }

    let bank = sqlx::query(
        "SELECT ba.currency,ba.ledger_account_id,a.account_type,a.is_active FROM bank_accounts ba JOIN accounts a ON a.tenant_id=ba.tenant_id AND a.id=ba.ledger_account_id WHERE ba.tenant_id=$1 AND ba.id=$2 AND ba.is_active=true FOR UPDATE OF ba,a"
    )
        .bind(principal.tenant_id).bind(input.bank_account_id).fetch_optional(&mut *tx).await;
    let bank = match bank {
        Ok(Some(row)) => row,
        _ => {
            return domain::error_response(
                StatusCode::CONFLICT,
                "active bank account with a mapped ledger account is required",
            );
        }
    };
    if bank.get::<String, _>("currency") != currency
        || bank.get::<String, _>("account_type") != "ASSET"
        || !bank.get::<bool, _>("is_active")
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bank account currency or ledger account type is incompatible",
        );
    }
    let bank_ledger: Uuid = bank.get("ledger_account_id");

    let control = sqlx::query(
        "SELECT account_type,is_active FROM accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(principal.tenant_id)
    .bind(input.control_account_id)
    .fetch_optional(&mut *tx)
    .await;
    let expected_control_type = if receipt { "ASSET" } else { "LIABILITY" };
    if !matches!(control, Ok(Some(ref row)) if row.get::<String,_>("account_type")==expected_control_type && row.get::<bool,_>("is_active"))
        || input.control_account_id == bank_ledger
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "control account must be active, tenant-local and of the correct account type",
        );
    }

    let period = sqlx::query(
        "SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )
        .bind(principal.tenant_id).bind(input.period_id).bind(&effective_date).fetch_optional(&mut *tx).await;
    if !matches!(period, Ok(Some(ref row)) if row.get::<String,_>("status")=="OPEN" && row.get::<bool,_>("date_valid"))
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "accounting period is closed or does not contain the settlement date",
        );
    }

    for allocation in &input.allocations {
        let invoice_sql = format!(
            "SELECT total_amount::text,currency,status,{invoice_party_col} AS party_id FROM {invoice_table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
        );
        let invoice = sqlx::query(sqlx::AssertSqlSafe(invoice_sql.as_str()))
            .bind(principal.tenant_id)
            .bind(allocation.invoice_id)
            .fetch_optional(&mut *tx)
            .await;
        let invoice = match invoice {
            Ok(Some(row)) => row,
            _ => {
                return domain::error_response(
                    StatusCode::CONFLICT,
                    "allocated invoice not found in this tenant",
                );
            }
        };
        if invoice.get::<String, _>("status") != "POSTED"
            || invoice.get::<Uuid, _>("party_id") != party
            || invoice.get::<String, _>("currency") != currency
        {
            return domain::error_response(
                StatusCode::CONFLICT,
                "allocation invoice must be posted and match party and currency",
            );
        }
        let allocated_sql = if receipt {
            "SELECT COALESCE(SUM(a.amount),0)::text FROM customer_receipt_allocations a JOIN customer_receipts d ON d.tenant_id=a.tenant_id AND d.id=a.receipt_id WHERE a.tenant_id=$1 AND a.invoice_id=$2 AND d.status='POSTED'"
        } else {
            "SELECT COALESCE(SUM(a.amount),0)::text FROM supplier_payment_allocations a JOIN supplier_payments d ON d.tenant_id=a.tenant_id AND d.id=a.payment_id WHERE a.tenant_id=$1 AND a.invoice_id=$2 AND d.status='POSTED'"
        };
        let already: String = match sqlx::query_scalar(allocated_sql)
            .bind(principal.tenant_id)
            .bind(allocation.invoice_id)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(v) => v,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "prior allocations unavailable",
                );
            }
        };
        let within_balance =
            sqlx::query_scalar::<_, bool>("SELECT $1::numeric <= $2::numeric - $3::numeric")
                .bind(&allocation.amount)
                .bind(invoice.get::<String, _>("total_amount"))
                .bind(already)
                .fetch_one(&mut *tx)
                .await;
        if !matches!(within_balance, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "allocation exceeds the invoice's remaining outstanding balance",
            );
        }
    }

    let journal_id = Uuid::new_v4();
    let journal_number = format!("AUTO-{}", journal_id.simple());
    let description = if receipt {
        "Customer receipt settlement"
    } else {
        "Supplier payment settlement"
    };
    if sqlx::query(
        "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8)"
    )
        .bind(journal_id).bind(principal.tenant_id).bind(input.period_id).bind(principal.user_id)
        .bind(journal_number).bind(&effective_date).bind(description).bind(&currency)
        .execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "settlement journal could not be created");
    }
    let (debit_account, credit_account) = if receipt {
        (bank_ledger, input.control_account_id)
    } else {
        (input.control_account_id, bank_ledger)
    };
    let (debit, credit) = if receipt {
        (total.as_str(), "0")
    } else {
        ("0", total.as_str())
    };
    let (debit2, credit2) = if receipt {
        ("0", total.as_str())
    } else {
        (total.as_str(), "0")
    };
    for (index, (account_id, debit_value, credit_value)) in [
        (debit_account, debit, credit),
        (credit_account, debit2, credit2),
    ]
    .iter()
    .enumerate()
    {
        if sqlx::query(
            "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)"
        )
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(journal_id).bind(account_id)
            .bind((index + 1) as i32).bind(description).bind(debit_value).bind(credit_value)
            .execute(&mut *tx).await.is_err()
        {
            return domain::error_response(StatusCode::CONFLICT, "settlement journal line rejected");
        }
    }
    if sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'")
        .bind(principal.tenant_id).bind(journal_id).execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "balanced settlement journal validation failed");
    }

    for allocation in &input.allocations {
        let insert = format!(
            "INSERT INTO {alloc_table}(id,tenant_id,{alloc_doc_col},invoice_id,amount) VALUES($1,$2,$3,$4,$5::numeric)"
        );
        if sqlx::query(sqlx::AssertSqlSafe(insert.as_str()))
            .bind(Uuid::new_v4())
            .bind(principal.tenant_id)
            .bind(document_id)
            .bind(allocation.invoice_id)
            .bind(&allocation.amount)
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return domain::error_response(StatusCode::CONFLICT, "invoice allocation rejected");
        }
    }
    let update = format!(
        "UPDATE {table} SET status='POSTED',bank_account_id=$3,posted_journal_id=$4 WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
    );
    if !sqlx::query(sqlx::AssertSqlSafe(update.as_str()))
        .bind(principal.tenant_id)
        .bind(document_id)
        .bind(input.bank_account_id)
        .bind(journal_id)
        .execute(&mut *tx)
        .await
        .map(|r| r.rows_affected() == 1)
        .unwrap_or(false)
    {
        return domain::error_response(StatusCode::CONFLICT, "settlement state transition failed");
    }
    let body = json!({
        "id": document_id,
        "status": "POSTED",
        "journal_id": journal_id,
        "bank_account_id": input.bank_account_id,
        "allocated_amount": total,
        "allocation_count": input.allocations.len()
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "settlement.posted",
        entity,
        document_id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idempotency_id, 200, body.clone())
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
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::settlement_header_sql;
    use crate::validation::positive_decimal;

    #[test]
    fn settlement_header_query_only_selects_approval_status_for_supplier_payments() {
        let receipt =
            settlement_header_sql("customer_receipts", "customer_id", "received_on", true);
        assert!(!receipt.contains("approval_status"));
        let payment = settlement_header_sql("supplier_payments", "supplier_id", "paid_on", false);
        assert!(payment.contains("approval_status"));
    }

    #[test]
    fn settlement_allocations_match_numeric_20_4_storage_precision() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("1250.2500"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("0.0000"));
        assert!(!positive_decimal("1.00001"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("-1.00"));
        assert!(!positive_decimal("+1.00"));
        assert!(!positive_decimal(".25"));
        assert!(!positive_decimal("1."));
        assert!(!positive_decimal("12345678901234567"));
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use crate::test_support::{
        connect_pools, post_financial_document, seed_accounting_period,
        seed_ap_payment_approval_rule, seed_bank_account, seed_customer, seed_customer_receipt,
        seed_customer_receipt_allocation, seed_identity, seed_journal_entry, seed_ledger_account,
        seed_sales_invoice, seed_supplier, seed_supplier_invoice, seed_supplier_payment, send_json,
    };
    use axum::http::StatusCode;
    use axum::{Router, http::Method};
    use serde_json::json;
    use sqlx::PgPool;
    use std::collections::HashMap;
    use std::str::FromStr;
    use uuid::Uuid;

    fn settlement_app(runtime: PgPool) -> Router {
        Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime),
            ..AppState::default()
        })
    }

    struct SettlementFixture {
        bank_account: Uuid,
        ledger_account: Uuid,
        receipt_control: Uuid,
        payment_control: Uuid,
        period: Uuid,
        customer: Uuid,
        supplier: Uuid,
    }

    async fn seed_settlement_fixture(
        admin: &PgPool,
        tenant: Uuid,
        _user: Uuid,
    ) -> SettlementFixture {
        let ledger_account = seed_ledger_account(admin, tenant, "1100", "ASSET").await;
        let receipt_control = seed_ledger_account(admin, tenant, "1150", "ASSET").await;
        let payment_control = seed_ledger_account(admin, tenant, "2100", "LIABILITY").await;
        let bank_account =
            seed_bank_account(admin, tenant, "BANK-001", "USD", Some(ledger_account)).await;
        let period = seed_accounting_period(
            admin,
            tenant,
            "December 2026",
            "2026-12-01",
            "2026-12-31",
            "OPEN",
        )
        .await;
        let customer = seed_customer(admin, tenant, "CUST-001", "Customer One").await;
        let supplier = seed_supplier(admin, tenant, "SUPP-001", "Supplier One").await;
        SettlementFixture {
            bank_account,
            ledger_account,
            receipt_control,
            payment_control,
            period,
            customer,
            supplier,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn posted_sales_invoice(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        f: &SettlementFixture,
        customer: Uuid,
        invoice_number: &str,
        currency: &str,
        total_amount: &str,
    ) -> Uuid {
        let invoice = seed_sales_invoice(
            admin,
            tenant,
            user,
            customer,
            invoice_number,
            currency,
            total_amount,
        )
        .await;
        let journal = seed_journal_entry(
            admin,
            tenant,
            user,
            f.period,
            &format!("JNL-{invoice_number}"),
            "2026-12-15",
            currency,
            "POSTED",
            &[
                (f.ledger_account, Uuid::new_v4(), total_amount, "0.0000"),
                (f.receipt_control, Uuid::new_v4(), "0.0000", total_amount),
            ],
        )
        .await;
        post_financial_document(admin, tenant, "sales_invoices", invoice, journal).await;
        invoice
    }

    #[allow(clippy::too_many_arguments)]
    async fn posted_supplier_invoice(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        f: &SettlementFixture,
        supplier: Uuid,
        invoice_number: &str,
        currency: &str,
        total_amount: &str,
    ) -> Uuid {
        let invoice = seed_supplier_invoice(
            admin,
            tenant,
            user,
            supplier,
            invoice_number,
            currency,
            total_amount,
        )
        .await;
        let journal = seed_journal_entry(
            admin,
            tenant,
            user,
            f.period,
            &format!("JNL-{invoice_number}"),
            "2026-12-15",
            currency,
            "POSTED",
            &[
                (f.payment_control, Uuid::new_v4(), total_amount, "0.0000"),
                (f.ledger_account, Uuid::new_v4(), "0.0000", total_amount),
            ],
        )
        .await;
        post_financial_document(admin, tenant, "supplier_invoices", invoice, journal).await;
        invoice
    }

    #[tokio::test]
    async fn post_customer_receipt_success_200_balanced_journal_and_allocation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-success",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-001",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-001",
            "USD",
            "1000.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "1000.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-success-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "response: {response}");
        assert_eq!(response["status"], "POSTED");
        assert_eq!(response["allocated_amount"], "1000.0000");
        assert_eq!(response["allocation_count"], 1);
        let journal_id = Uuid::from_str(
            response["journal_id"]
                .as_str()
                .expect("journal id must be a string"),
        )
        .expect("journal id must be a valid uuid");

        let journal_status: String =
            sqlx::query_scalar("SELECT status FROM journal_entries WHERE id=$1 AND tenant_id=$2")
                .bind(journal_id)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read settlement journal");
        assert_eq!(journal_status, "POSTED");

        let lines = sqlx::query(
            "SELECT account_id, debit::text AS debit, credit::text AS credit FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number",
        )
        .bind(tenant)
        .bind(journal_id)
        .fetch_all(&admin)
        .await
        .expect("read journal lines");
        assert_eq!(lines.len(), 2);
        let mut by_account = HashMap::new();
        for row in &lines {
            let account: Uuid = row.get("account_id");
            let debit: String = row.get("debit");
            let credit: String = row.get("credit");
            by_account.insert(account, (debit, credit));
        }
        assert_eq!(
            by_account.get(&f.ledger_account),
            Some(&("1000.0000".to_owned(), "0.0000".to_owned()))
        );
        assert_eq!(
            by_account.get(&f.receipt_control),
            Some(&("0.0000".to_owned(), "1000.0000".to_owned()))
        );

        let allocation_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customer_receipt_allocations WHERE tenant_id=$1 AND receipt_id=$2 AND invoice_id=$3",
        )
        .bind(tenant)
        .bind(receipt)
        .bind(invoice)
        .fetch_one(&admin)
        .await
        .expect("count allocations");
        assert_eq!(allocation_count, 1);

        let receipt_status: String =
            sqlx::query_scalar("SELECT status FROM customer_receipts WHERE id=$1 AND tenant_id=$2")
                .bind(receipt)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read receipt");
        assert_eq!(receipt_status, "POSTED");
        let posted_journal: Option<Uuid> = sqlx::query_scalar(
            "SELECT posted_journal_id FROM customer_receipts WHERE id=$1 AND tenant_id=$2",
        )
        .bind(receipt)
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("read posted journal link");
        assert_eq!(posted_journal, Some(journal_id));

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_partial_allocations_across_multiple_invoices() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-multi",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-002",
            "USD",
            "1500.0000",
            "2026-12-15",
        )
        .await;
        let invoice_one = posted_sales_invoice(
            &admin, tenant, user, &f, f.customer, "INV-002", "USD", "800.0000",
        )
        .await;
        let invoice_two = posted_sales_invoice(
            &admin, tenant, user, &f, f.customer, "INV-003", "USD", "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [
                {"invoice_id": invoice_one, "amount": "800.0000"},
                {"invoice_id": invoice_two, "amount": "700.0000"},
            ],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-multi-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "response: {response}");
        assert_eq!(response["status"], "POSTED");
        assert_eq!(response["allocated_amount"], "1500.0000");
        assert_eq!(response["allocation_count"], 2);

        let allocation_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customer_receipt_allocations WHERE tenant_id=$1 AND receipt_id=$2",
        )
        .bind(tenant)
        .bind(receipt)
        .fetch_one(&admin)
        .await
        .expect("count allocations");
        assert_eq!(allocation_count, 2);

        let receipt_status: String =
            sqlx::query_scalar("SELECT status FROM customer_receipts WHERE id=$1 AND tenant_id=$2")
                .bind(receipt)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read receipt");
        assert_eq!(receipt_status, "POSTED");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_bank_currency_mismatch_returns_422() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-currency",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let eur_ledger = seed_ledger_account(&admin, tenant, "1101", "ASSET").await;
        let _eur_bank =
            seed_bank_account(&admin, tenant, "BANK-EUR", "EUR", Some(eur_ledger)).await;
        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-003",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-004",
            "USD",
            "1000.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": _eur_bank,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "1000.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-currency-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            response["detail"],
            "bank account currency or ledger account type is incompatible"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_over_allocation_respects_prior_posted_allocations() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-over",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-005",
            "USD",
            "1000.0000",
        )
        .await;
        let prior_receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-PRIOR",
            "USD",
            "600.0000",
            "2026-12-10",
        )
        .await;
        seed_customer_receipt_allocation(&admin, tenant, prior_receipt, invoice, "600.0000").await;
        let prior_journal = seed_journal_entry(
            &admin,
            tenant,
            user,
            f.period,
            "JNL-RCPT-PRIOR",
            "2026-12-10",
            "USD",
            "POSTED",
            &[
                (f.ledger_account, Uuid::new_v4(), "600.0000", "0.0000"),
                (f.receipt_control, Uuid::new_v4(), "0.0000", "600.0000"),
            ],
        )
        .await;
        post_financial_document(
            &admin,
            tenant,
            "customer_receipts",
            prior_receipt,
            prior_journal,
        )
        .await;
        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-005",
            "USD",
            "500.0000",
            "2026-12-15",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "500.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-over-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "allocation exceeds the invoice's remaining outstanding balance"
        );

        let receipt_status: String =
            sqlx::query_scalar("SELECT status FROM customer_receipts WHERE id=$1 AND tenant_id=$2")
                .bind(receipt)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read receipt");
        assert_eq!(receipt_status, "DRAFT");
        let posted_journal: Option<Uuid> = sqlx::query_scalar(
            "SELECT posted_journal_id FROM customer_receipts WHERE id=$1 AND tenant_id=$2",
        )
        .bind(receipt)
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("read posted journal link");
        assert_eq!(posted_journal, None);
        let allocation_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customer_receipt_allocations WHERE tenant_id=$1 AND receipt_id=$2",
        )
        .bind(tenant)
        .bind(receipt)
        .fetch_one(&admin)
        .await
        .expect("count allocations");
        assert_eq!(allocation_count, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_closed_period_returns_422() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-closed",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-006",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-006",
            "USD",
            "1000.0000",
        )
        .await;
        sqlx::query("UPDATE accounting_periods SET status='CLOSED' WHERE id=$1 AND tenant_id=$2")
            .bind(f.period)
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("close accounting period");

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "1000.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-closed-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            response["detail"],
            "accounting period is closed or does not contain the settlement date"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_unknown_invoice_rolls_back_nothing_posted() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-rollback",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-007",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": Uuid::new_v4(), "amount": "1000.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-rollback-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "allocated invoice not found in this tenant"
        );

        let receipt_status: String =
            sqlx::query_scalar("SELECT status FROM customer_receipts WHERE id=$1 AND tenant_id=$2")
                .bind(receipt)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read receipt");
        assert_eq!(receipt_status, "DRAFT");
        let posted_journal: Option<Uuid> = sqlx::query_scalar(
            "SELECT posted_journal_id FROM customer_receipts WHERE id=$1 AND tenant_id=$2",
        )
        .bind(receipt)
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("read posted journal link");
        assert_eq!(posted_journal, None);
        let allocation_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customer_receipt_allocations WHERE tenant_id=$1 AND receipt_id=$2",
        )
        .bind(tenant)
        .bind(receipt)
        .fetch_one(&admin)
        .await
        .expect("count allocations");
        assert_eq!(allocation_count, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_idempotency_replay_and_conflicting_payload() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-idem",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-008",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-008",
            "USD",
            "1000.0000",
        )
        .await;
        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "1000.0000"}],
        });

        let (first_status, first_response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-idem-001"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(first_status, StatusCode::OK, "response: {first_response}");
        assert_eq!(first_response["status"], "POSTED");
        let first_journal_id = first_response["journal_id"].clone();

        let (replay_status, replay_response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-idem-001"),
            Some(body),
        )
        .await;
        assert_eq!(replay_status, StatusCode::OK, "response: {replay_response}");
        assert_eq!(replay_response["status"], "POSTED");
        assert_eq!(replay_response["journal_id"], first_journal_id);

        let conflicting_body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "500.0000"}],
        });
        let (conflict_status, _) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-idem-001"),
            Some(conflicting_body),
        )
        .await;
        assert_eq!(conflict_status, StatusCode::CONFLICT);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_customer_receipt_duplicate_invoice_allocations_returns_400() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-receipt-dup",
            &["finance.customer_receipts.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let receipt = seed_customer_receipt(
            &admin,
            tenant,
            user,
            f.customer,
            "RCPT-009",
            "USD",
            "1000.0000",
            "2026-12-15",
        )
        .await;
        let invoice = posted_sales_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.customer,
            "INV-009",
            "USD",
            "1000.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.receipt_control,
            "period_id": f.period,
            "allocations": [
                {"invoice_id": invoice, "amount": "500.0000"},
                {"invoice_id": invoice, "amount": "500.0000"},
            ],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/customer-receipts/{receipt}/post"),
            &token,
            Some("settlement-receipt-dup-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            response["detail"],
            "duplicate invoice allocations are not allowed"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_supplier_payment_approved_200_balanced_journal() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-payment-approved",
            &["finance.supplier_payments.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            f.supplier,
            "PAY-001",
            "USD",
            "700.0000",
            "2026-12-15",
            "APPROVED",
        )
        .await;
        let invoice = posted_supplier_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.supplier,
            "INV-P-001",
            "USD",
            "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.payment_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "700.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &token,
            Some("settlement-payment-approved-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "response: {response}");
        assert_eq!(response["status"], "POSTED");
        assert_eq!(response["allocated_amount"], "700.0000");
        assert_eq!(response["allocation_count"], 1);
        let journal_id = Uuid::from_str(
            response["journal_id"]
                .as_str()
                .expect("journal id must be a string"),
        )
        .expect("journal id must be a valid uuid");

        let journal_status: String =
            sqlx::query_scalar("SELECT status FROM journal_entries WHERE id=$1 AND tenant_id=$2")
                .bind(journal_id)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read settlement journal");
        assert_eq!(journal_status, "POSTED");

        let lines = sqlx::query(
            "SELECT account_id, debit::text AS debit, credit::text AS credit FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number",
        )
        .bind(tenant)
        .bind(journal_id)
        .fetch_all(&admin)
        .await
        .expect("read journal lines");
        assert_eq!(lines.len(), 2);
        let mut by_account = HashMap::new();
        for row in &lines {
            let account: Uuid = row.get("account_id");
            let debit: String = row.get("debit");
            let credit: String = row.get("credit");
            by_account.insert(account, (debit, credit));
        }
        assert_eq!(
            by_account.get(&f.payment_control),
            Some(&("700.0000".to_owned(), "0.0000".to_owned()))
        );
        assert_eq!(
            by_account.get(&f.ledger_account),
            Some(&("0.0000".to_owned(), "700.0000".to_owned()))
        );

        let payment_status: String =
            sqlx::query_scalar("SELECT status FROM supplier_payments WHERE id=$1 AND tenant_id=$2")
                .bind(payment)
                .bind(tenant)
                .fetch_one(&admin)
                .await
                .expect("read payment");
        assert_eq!(payment_status, "POSTED");
        let posted_journal: Option<Uuid> = sqlx::query_scalar(
            "SELECT posted_journal_id FROM supplier_payments WHERE id=$1 AND tenant_id=$2",
        )
        .bind(payment)
        .bind(tenant)
        .fetch_one(&admin)
        .await
        .expect("read posted journal link");
        assert_eq!(posted_journal, Some(journal_id));

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_supplier_payment_held_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-payment-held",
            &["finance.supplier_payments.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            f.supplier,
            "PAY-002",
            "USD",
            "700.0000",
            "2026-12-15",
            "HELD",
        )
        .await;
        let invoice = posted_supplier_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.supplier,
            "INV-P-002",
            "USD",
            "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.payment_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "700.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &token,
            Some("settlement-payment-held-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "payment is on hold and cannot be posted"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_supplier_payment_rejected_returns_409() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-payment-rejected",
            &["finance.supplier_payments.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            f.supplier,
            "PAY-003",
            "USD",
            "700.0000",
            "2026-12-15",
            "REJECTED",
        )
        .await;
        let invoice = posted_supplier_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.supplier,
            "INV-P-003",
            "USD",
            "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.payment_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "700.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &token,
            Some("settlement-payment-rejected-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            response["detail"],
            "payment was rejected and cannot be posted"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_supplier_payment_pending_requires_approval_403() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-payment-pending-rule",
            &["finance.supplier_payments.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        seed_ap_payment_approval_rule(&admin, tenant, user, "1.0000", "10000.0000", false).await;
        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            f.supplier,
            "PAY-004",
            "USD",
            "700.0000",
            "2026-12-15",
            "PENDING",
        )
        .await;
        let invoice = posted_supplier_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.supplier,
            "INV-P-004",
            "USD",
            "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.payment_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "700.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &token,
            Some("settlement-payment-pending-rule-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            response["detail"],
            "payment requires approval before posting"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn post_supplier_payment_pending_auto_approves_without_rules() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "settlement-payment-pending-auto",
            &["finance.supplier_payments.post"],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let f = seed_settlement_fixture(&admin, tenant, user).await;

        let payment = seed_supplier_payment(
            &admin,
            tenant,
            user,
            f.supplier,
            "PAY-005",
            "USD",
            "700.0000",
            "2026-12-15",
            "PENDING",
        )
        .await;
        let invoice = posted_supplier_invoice(
            &admin,
            tenant,
            user,
            &f,
            f.supplier,
            "INV-P-005",
            "USD",
            "700.0000",
        )
        .await;

        let body = json!({
            "bank_account_id": f.bank_account,
            "control_account_id": f.payment_control,
            "period_id": f.period,
            "allocations": [{"invoice_id": invoice, "amount": "700.0000"}],
        });

        let (status, response) = send_json(
            &settlement_app(runtime.clone()),
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &token,
            Some("settlement-payment-pending-auto-001"),
            Some(body),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "response: {response}");
        assert_eq!(response["status"], "POSTED");

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

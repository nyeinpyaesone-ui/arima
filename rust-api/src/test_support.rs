//! Shared helpers for PostgreSQL-backed Rust HTTP route tests.

use std::env;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

pub(crate) struct TestIdentity {
    pub(crate) tenant: Uuid,
    pub(crate) user: Uuid,
    pub(crate) token: String,
    /// OIDC issuer that signed `token`. `signed_test_oidc_token` clobbers process-global
    /// OIDC env vars per call, so callers must re-point `ARIMA_OIDC_ISSUER` (and the JWKS
    /// URL) at this issuer before using `token`, otherwise JWT validation fails with 401
    /// instead of reaching authorization (403).
    pub(crate) issuer: String,
    pub(crate) server: tokio::task::JoinHandle<()>,
}

impl TestIdentity {
    /// Wait for the local JWKS response and remove test-scoped OIDC env vars.
    pub(crate) async fn finish(self) {
        self.server.await.expect("complete local JWKS response");
        unsafe {
            for name in [
                "ARIMA_TEST_ALLOW_HTTP",
                "ARIMA_OIDC_ISSUER",
                "ARIMA_OIDC_AUDIENCE",
                "ARIMA_OIDC_TENANT_CLAIM",
                "ARIMA_OIDC_JWKS_URL",
            ] {
                env::remove_var(name);
            }
        }
    }
}

pub(crate) async fn connect_pools() -> (PgPool, PgPool) {
    let admin_url =
        env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
    let runtime_url = env::var("RUST_DATABASE_URL")
        .or_else(|_| env::var("DATABASE_URL"))
        .expect("non-owner runtime database URL is required");
    let admin = PgPoolOptions::new()
        .max_connections(4)
        .connect(&admin_url)
        .await
        .expect("connect as isolated fixture administrator");
    let runtime = PgPoolOptions::new()
        .max_connections(6)
        .connect(&runtime_url)
        .await
        .expect("connect as non-owner runtime role");
    (admin, runtime)
}

pub(crate) async fn seed_identity(
    admin: &PgPool,
    suffix: &str,
    permissions: &[&str],
) -> TestIdentity {
    let tenant = Uuid::new_v4();
    let user = Uuid::new_v4();
    let role = Uuid::new_v4();
    let subject = format!("{suffix}-subject-{user}");
    let (token, issuer, server) = crate::auth::signed_test_oidc_token(tenant, &subject).await;

    sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,$2,$3)")
        .bind(tenant)
        .bind(format!("Route fixture {suffix}"))
        .bind(format!("{suffix}-{tenant}"))
        .execute(admin)
        .await
        .expect("create isolated tenant");
    sqlx::query(
        "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
         VALUES($1,$2,$3,'test-only','Route fixture user')",
    )
    .bind(user)
    .bind(tenant)
    .bind(format!("{user}@example.test"))
    .execute(admin)
    .await
    .expect("create tenant user");
    sqlx::query("INSERT INTO roles(id,tenant_id,name) VALUES($1,$2,'Route fixture role')")
        .bind(role)
        .bind(tenant)
        .execute(admin)
        .await
        .expect("create tenant role");
    sqlx::query("INSERT INTO user_roles(tenant_id,user_id,role_id) VALUES($1,$2,$3)")
        .bind(tenant)
        .bind(user)
        .bind(role)
        .execute(admin)
        .await
        .expect("assign role to tenant user");
    sqlx::query(
        "INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(user)
    .bind(&issuer)
    .bind(&subject)
    .execute(admin)
    .await
    .expect("link signed OIDC subject");

    for permission in permissions {
        let granted = sqlx::query(
            "INSERT INTO role_permissions(tenant_id,role_id,permission_id)
             SELECT $2,$1,id FROM permissions WHERE code=$3
             ON CONFLICT DO NOTHING",
        )
        .bind(role)
        .bind(tenant)
        .bind(*permission)
        .execute(admin)
        .await
        .expect("grant fixture permission");
        assert_eq!(
            granted.rows_affected(),
            1,
            "fixture permission {permission} must exist"
        );
    }

    TestIdentity {
        tenant,
        user,
        token,
        issuer,
        server,
    }
}

pub(crate) async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    idempotency_key: Option<&str>,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).expect("build test request"))
        .await
        .expect("dispatch test request");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read test response body");
    let value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("response body must be JSON")
    };
    (status, value)
}

pub(crate) async fn seed_stock_receipt(
    admin: &PgPool,
    tenant: Uuid,
    warehouse: Uuid,
    item: Uuid,
    user: Uuid,
    quantity: &str,
) {
    let mut tx = admin
        .begin()
        .await
        .expect("begin stock fixture transaction");
    sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("set tenant context for stock fixture");
    sqlx::query(
        "INSERT INTO stock_movements
         (id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by)
         VALUES($1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'TEST_FIXTURE',$6,$7)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .bind(quantity)
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .execute(&mut *tx)
    .await
    .expect("seed stock receipt movement");
    tx.commit().await.expect("commit stock fixture transaction");
}

/// Seed a stock balance row directly for a tenant warehouse/item pair.
pub(crate) async fn seed_stock_balance(
    admin: &PgPool,
    tenant: Uuid,
    warehouse: Uuid,
    item: Uuid,
    on_hand: &str,
    reserved: &str,
) {
    let mut tx = admin
        .begin()
        .await
        .expect("begin stock balance fixture transaction");
    sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("set tenant context for stock balance fixture");
    sqlx::query(
        "INSERT INTO stock_balances
         (id,tenant_id,warehouse_id,item_id,quantity_on_hand,quantity_reserved)
         VALUES($1,$2,$3,$4,$5::numeric,$6::numeric)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .bind(on_hand)
    .bind(reserved)
    .execute(&mut *tx)
    .await
    .expect("seed stock balance");
    tx.commit()
        .await
        .expect("commit stock balance fixture transaction");
}

/// Seed an active stock reservation row for a tenant warehouse/item pair.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_stock_reservation(
    pool: &PgPool,
    tenant: Uuid,
    warehouse: Uuid,
    item: Uuid,
    reference_type: &str,
    reference_id: &str,
    quantity: &str,
    status: &str,
    created_by: Uuid,
) -> Uuid {
    let mut tx = pool
        .begin()
        .await
        .expect("begin stock reservation fixture transaction");
    sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("set tenant context for stock reservation fixture");
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO stock_reservations
         (id,tenant_id,warehouse_id,item_id,reference_type,reference_id,quantity,status,created_by)
         VALUES($1,$2,$3,$4,$5,$6,$7::numeric,'ACTIVE',$8)",
    )
    .bind(id)
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .bind(reference_type)
    .bind(reference_id)
    .bind(quantity)
    .bind(created_by)
    .execute(&mut *tx)
    .await
    .expect("seed active stock reservation");
    if status != "ACTIVE" {
        sqlx::query(
            "UPDATE stock_reservations SET status=$1, updated_at=now() WHERE tenant_id=$2 AND id=$3",
        )
        .bind(status)
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect("transition seeded stock reservation");
    }
    tx.commit()
        .await
        .expect("commit stock reservation fixture transaction");
    id
}

/// Seed a chart-of-accounts row and return its id.
pub(crate) async fn seed_ledger_account(
    admin: &PgPool,
    tenant: Uuid,
    code: &str,
    account_type: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    let normal_balance = if account_type == "ASSET" || account_type == "EXPENSE" {
        "DEBIT"
    } else {
        "CREDIT"
    };
    sqlx::query(
        "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance,is_active)
         VALUES($1,$2,$3,$4,$5,$6,true)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .bind(format!("{code} account"))
    .bind(account_type)
    .bind(normal_balance)
    .execute(admin)
    .await
    .expect("seed ledger account");
    id
}

/// Seed an active bank account optionally mapped to a ledger account.
pub(crate) async fn seed_bank_account(
    admin: &PgPool,
    tenant: Uuid,
    code: &str,
    currency: &str,
    ledger_account_id: Option<Uuid>,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO bank_accounts(id,tenant_id,code,name,bank_name,account_reference,currency,is_active,ledger_account_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,true,$8)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .bind(format!("{code} bank account"))
    .bind(format!("Bank of {code}"))
    .bind(format!("REF-{code}"))
    .bind(currency)
    .bind(ledger_account_id)
    .execute(admin)
    .await
    .expect("seed bank account");
    id
}

/// Seed bank statement lines and return their ids.
pub(crate) async fn seed_bank_statement_lines(
    admin: &PgPool,
    tenant: Uuid,
    bank_account_id: Uuid,
    entries: &[(&str, &str, &str, &str)],
) -> Vec<Uuid> {
    let mut ids = Vec::with_capacity(entries.len());
    for (external_reference, transaction_date, amount, currency) in entries {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO bank_statement_lines
             (id,tenant_id,bank_account_id,external_reference,transaction_date,description,amount,currency,reconciled)
             VALUES($1,$2,$3,$4,$5::date,'',$6::numeric,$7,false)",
        )
        .bind(id)
        .bind(tenant)
        .bind(bank_account_id)
        .bind(*external_reference)
        .bind(*transaction_date)
        .bind(*amount)
        .bind(*currency)
        .execute(admin)
        .await
        .expect("seed bank statement line");
        ids.push(id);
    }
    ids
}

/// Seed an accounting period and return its id.
pub(crate) async fn seed_accounting_period(
    admin: &PgPool,
    tenant: Uuid,
    name: &str,
    starts_on: &str,
    ends_on: &str,
    status: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on,status)
         VALUES($1,$2,$3,$4::date,$5::date,$6)",
    )
    .bind(id)
    .bind(tenant)
    .bind(name)
    .bind(starts_on)
    .bind(ends_on)
    .bind(status)
    .execute(admin)
    .await
    .expect("seed accounting period");
    id
}

/// Seed a balanced journal entry. Journals are inserted as DRAFT, lines are
/// added while mutable, and only then transitioned to POSTED so the
/// immutability and deferred balance triggers see a consistent state.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_journal_entry(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    period_id: Uuid,
    journal_number: &str,
    effective_date: &str,
    currency: &str,
    status: &str,
    lines: &[(Uuid, Uuid, &str, &str)],
) -> Uuid {
    assert!(
        status == "DRAFT" || status == "POSTED",
        "unsupported journal status {status}"
    );
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency,status)
         VALUES($1,$2,$3,$4,$5,$6::date,'fixture journal',$7,'DRAFT')",
    )
    .bind(id)
    .bind(tenant)
    .bind(period_id)
    .bind(user)
    .bind(journal_number)
    .bind(effective_date)
    .bind(currency)
    .execute(admin)
    .await
    .expect("seed draft journal entry");
    for (index, (account_id, line_id, debit, credit)) in lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit)
             VALUES($1,$2,$3,$4,$5,'',$6::numeric,$7::numeric)",
        )
        .bind(*line_id)
        .bind(tenant)
        .bind(id)
        .bind(*account_id)
        .bind((index + 1) as i32)
        .bind(*debit)
        .bind(*credit)
        .execute(admin)
        .await
        .expect("seed journal line");
    }
    if status == "POSTED" {
        let updated = sqlx::query(
            "UPDATE journal_entries SET status='POSTED', posted_at=now()
             WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'",
        )
        .bind(tenant)
        .bind(id)
        .execute(admin)
        .await
        .expect("post fixture journal entry");
        assert_eq!(updated.rows_affected(), 1);
    }
    id
}

pub(crate) async fn seed_customer(admin: &PgPool, tenant: Uuid, code: &str, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO customers(id,tenant_id,code,name,currency,is_active) VALUES($1,$2,$3,$4,'USD',true)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .bind(name)
    .execute(admin)
    .await
    .expect("seed customer");
    id
}

pub(crate) async fn seed_supplier(admin: &PgPool, tenant: Uuid, code: &str, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO suppliers(id,tenant_id,code,name,is_active) VALUES($1,$2,$3,$4,true)")
        .bind(id)
        .bind(tenant)
        .bind(code)
        .bind(name)
        .execute(admin)
        .await
        .expect("seed supplier");
    id
}

/// Seed a DRAFT sales invoice. Posted documents must first receive children
/// and a posted journal link, then transition with `post_financial_document`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_sales_invoice(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    customer_id: Uuid,
    invoice_number: &str,
    currency: &str,
    total_amount: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO sales_invoices(id,tenant_id,customer_id,invoice_number,currency,subtotal,tax_amount,total_amount,status,created_by)
         VALUES($1,$2,$3,$4,$5,$5::numeric,0::numeric,$6::numeric,'DRAFT',$7)",
    )
    .bind(id)
    .bind(tenant)
    .bind(customer_id)
    .bind(invoice_number)
    .bind(currency)
    .bind(total_amount)
    .bind(user)
    .execute(admin)
    .await
    .expect("seed draft sales invoice");
    id
}

/// Seed a DRAFT supplier invoice.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_supplier_invoice(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    supplier_id: Uuid,
    invoice_number: &str,
    currency: &str,
    total_amount: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO supplier_invoices(id,tenant_id,supplier_id,invoice_number,currency,subtotal,tax_amount,total_amount,status,created_by)
         VALUES($1,$2,$3,$4,$5,$5::numeric,0::numeric,$6::numeric,'DRAFT',$7)",
    )
    .bind(id)
    .bind(tenant)
    .bind(supplier_id)
    .bind(invoice_number)
    .bind(currency)
    .bind(total_amount)
    .bind(user)
    .execute(admin)
    .await
    .expect("seed draft supplier invoice");
    id
}

/// Seed a DRAFT customer receipt.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_customer_receipt(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    customer_id: Uuid,
    receipt_number: &str,
    currency: &str,
    amount: &str,
    received_on: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO customer_receipts(id,tenant_id,customer_id,receipt_number,currency,amount,received_on,status,created_by)
         VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,'DRAFT',$8)",
    )
    .bind(id)
    .bind(tenant)
    .bind(customer_id)
    .bind(receipt_number)
    .bind(currency)
    .bind(amount)
    .bind(received_on)
    .bind(user)
    .execute(admin)
    .await
    .expect("seed draft customer receipt");
    id
}

/// Seed a DRAFT supplier payment with the requested AP approval state.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_supplier_payment(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    supplier_id: Uuid,
    payment_number: &str,
    currency: &str,
    amount: &str,
    paid_on: &str,
    approval_status: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO supplier_payments(id,tenant_id,supplier_id,payment_number,currency,amount,paid_on,status,approval_status,created_by)
         VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,'DRAFT',$8,$9)",
    )
    .bind(id)
    .bind(tenant)
    .bind(supplier_id)
    .bind(payment_number)
    .bind(currency)
    .bind(amount)
    .bind(paid_on)
    .bind(approval_status)
    .bind(user)
    .execute(admin)
    .await
    .expect("seed draft supplier payment");
    id
}

pub(crate) async fn seed_customer_receipt_allocation(
    admin: &PgPool,
    tenant: Uuid,
    receipt_id: Uuid,
    invoice_id: Uuid,
    amount: &str,
) {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO customer_receipt_allocations(id,tenant_id,receipt_id,invoice_id,amount) VALUES($1,$2,$3,$4,$5::numeric)",
    )
    .bind(id)
    .bind(tenant)
    .bind(receipt_id)
    .bind(invoice_id)
    .bind(amount)
    .execute(admin)
    .await
    .expect("seed customer receipt allocation");
}

pub(crate) async fn seed_supplier_payment_allocation(
    admin: &PgPool,
    tenant: Uuid,
    payment_id: Uuid,
    invoice_id: Uuid,
    amount: &str,
) {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO supplier_payment_allocations(id,tenant_id,payment_id,invoice_id,amount) VALUES($1,$2,$3,$4,$5::numeric)",
    )
    .bind(id)
    .bind(tenant)
    .bind(payment_id)
    .bind(invoice_id)
    .bind(amount)
    .execute(admin)
    .await
    .expect("seed supplier payment allocation");
}

/// Link a DRAFT financial document to a posted journal and transition it to
/// POSTED in one guarded update.
pub(crate) async fn post_financial_document(
    admin: &PgPool,
    tenant: Uuid,
    table: &str,
    document_id: Uuid,
    journal_id: Uuid,
) {
    let sql = match table {
        "sales_invoices" => {
            "UPDATE sales_invoices SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
        }
        "supplier_invoices" => {
            "UPDATE supplier_invoices SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
        }
        "customer_receipts" => {
            "UPDATE customer_receipts SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
        }
        "supplier_payments" => {
            "UPDATE supplier_payments SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
        }
        other => panic!("unsupported financial document table {other}"),
    };
    let updated = sqlx::query(sql)
        .bind(tenant)
        .bind(document_id)
        .bind(journal_id)
        .execute(admin)
        .await
        .expect("post seeded financial document");
    assert_eq!(
        updated.rows_affected(),
        1,
        "document {document_id} in {table} must be a draft before posting"
    );
}

/// Force a DRAFT financial document to POSTED while bypassing the posting
/// guard triggers, used only to seed deliberately inconsistent data for the
/// integrity report tests.
pub(crate) async fn force_post_financial_document(
    admin: &PgPool,
    tenant: Uuid,
    table: &str,
    document_id: Uuid,
    journal_id: Option<Uuid>,
) {
    let sql = match table {
        "sales_invoices" => {
            "UPDATE sales_invoices SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2"
        }
        "supplier_invoices" => {
            "UPDATE supplier_invoices SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2"
        }
        "customer_receipts" => {
            "UPDATE customer_receipts SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2"
        }
        "supplier_payments" => {
            "UPDATE supplier_payments SET posted_journal_id=$3,status='POSTED' WHERE tenant_id=$1 AND id=$2"
        }
        other => panic!("unsupported financial document table {other}"),
    };
    let mut tx = admin
        .begin()
        .await
        .expect("begin forced posting fixture transaction");
    sqlx::query("SET LOCAL session_replication_role = 'replica'")
        .execute(&mut *tx)
        .await
        .expect("disable guard triggers for inconsistent fixture");
    let updated = sqlx::query(sql)
        .bind(tenant)
        .bind(document_id)
        .bind(journal_id)
        .execute(&mut *tx)
        .await
        .expect("force post inconsistent fixture document");
    assert_eq!(updated.rows_affected(), 1);
    tx.commit()
        .await
        .expect("commit forced posting fixture transaction");
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn seed_ap_payment_approval_rule(
    admin: &PgPool,
    tenant: Uuid,
    user: Uuid,
    min_amount: &str,
    max_amount: &str,
    auto_approve: bool,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO ap_payment_approval_rules(id,tenant_id,min_amount,max_amount,requires_dual_approval,auto_approve,is_active,created_by)
         VALUES($1,$2,$3::numeric,$4::numeric,false,$5,true,$6)",
    )
    .bind(id)
    .bind(tenant)
    .bind(min_amount)
    .bind(max_amount)
    .bind(auto_approve)
    .bind(user)
    .execute(admin)
    .await
    .expect("seed AP payment approval rule");
    id
}

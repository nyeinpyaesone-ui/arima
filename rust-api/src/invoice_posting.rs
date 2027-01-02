use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

#[derive(Debug, Deserialize)]
struct InvoicePostingInput {
    period_id: Uuid,
    effective_date: String,
    debit_account_id: Uuid,
    credit_account_id: Uuid,
    tax_account_id: Option<Uuid>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/sales/invoices/{invoice_id}/post",
            post(post_sales_invoice),
        )
        .route(
            "/finance/supplier-invoices/{invoice_id}/post",
            post(post_supplier_invoice),
        )
}

// Three-way match a PO-backed supplier invoice at posting time. The PO line row
// is locked before reading posted invoice consumption so concurrent postings cannot
// both consume the same received quantity.
async fn verify_supplier_invoice_three_way_match(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    invoice_id: Uuid,
    purchase_order_id: Uuid,
) -> Result<(), StatusCode> {
    let source_lines = sqlx::query(
        "SELECT DISTINCT purchase_order_line_id FROM supplier_invoice_lines WHERE tenant_id=$1 AND invoice_id=$2 ORDER BY purchase_order_line_id"
    )
    .bind(tenant_id)
    .bind(invoice_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    if source_lines.is_empty() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    for source in source_lines {
        let Some(po_line_id) = source
            .try_get::<Option<Uuid>, _>("purchase_order_line_id")
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        else {
            // A PO-backed invoice must map every invoice line to a PO line.
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        };

        let po_line = sqlx::query(
            "SELECT purchase_order_id,item_id,quantity_received::text AS quantity_received,unit_price::text AS unit_price FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
        )
        .bind(tenant_id)
        .bind(po_line_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;

        if po_line.get::<Uuid, _>("purchase_order_id") != purchase_order_id {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }

        let item_id: Uuid = po_line.get("item_id");
        let ordered_unit_price: String = po_line.get("unit_price");
        let received_quantity: String = po_line.get("quantity_received");

        let current = sqlx::query(
            "SELECT COALESCE(SUM(quantity),0)::text AS quantity, COALESCE(bool_and(item_id=$3),false) AS item_matches, COALESCE(bool_and(unit_price=$4::numeric),false) AS price_matches FROM supplier_invoice_lines WHERE tenant_id=$1 AND invoice_id=$2 AND purchase_order_line_id=$5"
        )
        .bind(tenant_id)
        .bind(invoice_id)
        .bind(item_id)
        .bind(&ordered_unit_price)
        .bind(po_line_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

        if !current.get::<bool, _>("item_matches") || !current.get::<bool, _>("price_matches") {
            // No automatic price tolerance is enabled. A variance requires an
            // explicitly approved PO amendment rather than silent invoice posting.
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }

        let previously_invoiced = sqlx::query_scalar::<_, String>(
            "SELECT COALESCE(SUM(line.quantity),0)::text FROM supplier_invoice_lines line JOIN supplier_invoices invoice ON invoice.tenant_id=line.tenant_id AND invoice.id=line.invoice_id WHERE line.tenant_id=$1 AND line.purchase_order_line_id=$2 AND line.invoice_id<>$3 AND invoice.status='POSTED'"
        )
        .bind(tenant_id)
        .bind(po_line_id)
        .bind(invoice_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

        let within_received_quantity = sqlx::query_scalar::<_, bool>(
            "SELECT $1::numeric > 0 AND $1::numeric <= $2::numeric - $3::numeric",
        )
        .bind(current.get::<String, _>("quantity"))
        .bind(&received_quantity)
        .bind(&previously_invoiced)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

        if !within_received_quantity {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }

    Ok(())
}

async fn post_sales_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(invoice_id): Path<Uuid>,
    Json(input): Json<InvoicePostingInput>,
) -> Response {
    post_invoice(state, headers, invoice_id, input, true).await
}

async fn post_supplier_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(invoice_id): Path<Uuid>,
    Json(input): Json<InvoicePostingInput>,
) -> Response {
    post_invoice(state, headers, invoice_id, input, false).await
}

async fn post_invoice(
    state: AppState,
    headers: HeaderMap,
    invoice_id: Uuid,
    input: InvoicePostingInput,
    sales: bool,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let table = if sales {
        "sales_invoices"
    } else {
        "supplier_invoices"
    };
    let permission = if sales {
        "sales.invoices.post"
    } else {
        "finance.supplier_invoices.post"
    };
    let entity = if sales {
        "sales_invoice"
    } else {
        "supplier_invoice"
    };
    let credit_type = if sales { "REVENUE" } else { "LIABILITY" };
    let debit_types: &[&str] = if sales {
        &["ASSET"]
    } else {
        &["EXPENSE", "ASSET"]
    };

    let principal = match domain::authorize(&headers, &pool, permission).await {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let idem = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if input.effective_date.len() != 10 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "effective_date must use YYYY-MM-DD",
        );
    }

    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => {
            eprintln!("begin_tenant failed for invoice post");
            return domain::error_response(status, "database unavailable");
        }
    };
    let principal = match domain::authorize_principal(&principal, permission) {
        Ok(p) => p,
        Err(status) => return domain::error_response(status, "authorization failed"),
    };
    let request = json!({
        "operation": "post_invoice",
        "kind": entity,
        "invoice_id": invoice_id,
        "period_id": input.period_id,
        "effective_date": input.effective_date,
        "debit_account_id": input.debit_account_id,
        "credit_account_id": input.credit_account_id,
        "tax_account_id": input.tax_account_id
    });
    let idempotency_id =
        match domain::claim_idempotency_or_replay(&mut tx, principal.tenant_id, idem, &request)
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };

    let invoice_sql = format!(
        "SELECT currency,subtotal::text,tax_amount::text,total_amount::text,status,posted_journal_id FROM {table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    );
    let invoice = sqlx::query(sqlx::AssertSqlSafe(invoice_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(invoice_id)
        .fetch_optional(&mut *tx)
        .await;
    let invoice = match invoice {
        Ok(Some(row)) => row,
        Ok(None) => return domain::error_response(StatusCode::NOT_FOUND, "invoice not found"),
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "invoice unavailable");
        }
    };
    if invoice.get::<String, _>("status") != "DRAFT"
        || invoice
            .try_get::<Option<Uuid>, _>("posted_journal_id")
            .ok()
            .flatten()
            .is_some()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only an unposted draft invoice can be posted",
        );
    }
    let currency: String = invoice.get("currency");
    let subtotal: String = invoice.get("subtotal");
    let tax_amount: String = invoice.get("tax_amount");
    let total_amount: String = invoice.get("total_amount");
    let tax_is_positive = match sqlx::query_scalar::<_, bool>("SELECT $1::numeric > 0")
        .bind(&tax_amount)
        .fetch_one(&mut *tx)
        .await
    {
        Ok(v) => v,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "invoice amount unavailable",
            );
        }
    };
    // The journal line constraint requires every line to carry a positive amount.
    // Validate the invoice equation here as well: otherwise negative tax or a stale/
    // inconsistent header can create an unbalanced journal or a permanently unpostable invoice.
    let amounts_valid = sqlx::query_scalar::<_, bool>(
        "SELECT $1::numeric > 0 AND $2::numeric >= 0 AND $3::numeric > 0 AND $1::numeric + $2::numeric = $3::numeric"
    )
        .bind(&subtotal)
        .bind(&tax_amount)
        .bind(&total_amount)
        .fetch_one(&mut *tx)
        .await;
    if !matches!(amounts_valid, Ok(true)) {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice subtotal and tax must be non-negative and sum exactly to a positive total",
        );
    }

    // Re-read persisted invoice lines under the invoice row lock. Draft line rows can
    // otherwise drift from the header after creation and produce a valid-looking but
    // financially incorrect journal.
    let line_table = if sales {
        "sales_invoice_lines"
    } else {
        "supplier_invoice_lines"
    };
    let line_totals_sql = format!(
        "SELECT COUNT(*)::bigint AS line_count, COALESCE(SUM(line_total), 0)::text AS line_total FROM {line_table} WHERE tenant_id=$1 AND invoice_id=$2"
    );
    let line_totals = sqlx::query(sqlx::AssertSqlSafe(line_totals_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(invoice_id)
        .fetch_one(&mut *tx)
        .await;
    let line_totals = match line_totals {
        Ok(row) => row,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "invoice lines unavailable",
            );
        }
    };
    let line_count: i64 = line_totals.get("line_count");
    let line_total: String = line_totals.get("line_total");
    let lines_match =
        sqlx::query_scalar::<_, bool>("SELECT $1::bigint > 0 AND $2::numeric = $3::numeric")
            .bind(line_count)
            .bind(&line_total)
            .bind(&subtotal)
            .fetch_one(&mut *tx)
            .await;
    if !matches!(lines_match, Ok(true)) {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice lines must exist and sum exactly to the invoice subtotal",
        );
    }
    if !sales {
        let purchase_order_id = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT purchase_order_id FROM supplier_invoices WHERE tenant_id=$1 AND id=$2",
        )
        .bind(principal.tenant_id)
        .bind(invoice_id)
        .fetch_one(&mut *tx)
        .await;
        let purchase_order_id = match purchase_order_id {
            Ok(value) => value,
            Err(_) => {
                return domain::error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "supplier invoice source unavailable",
                );
            }
        };
        if let Some(purchase_order_id) = purchase_order_id
            && let Err(status) = verify_supplier_invoice_three_way_match(
                &mut tx,
                principal.tenant_id,
                invoice_id,
                purchase_order_id,
            )
            .await
        {
            return domain::error_response(
                status,
                "supplier invoice failed PO, accepted-receipt, item, price or remaining-quantity matching",
            );
        }
    }

    let tax_account_id = match (tax_is_positive, input.tax_account_id) {
        (true, None) => {
            return domain::error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "tax account is required when tax amount is positive",
            );
        }
        (_, tax_account_id) => tax_account_id,
    };

    let period = sqlx::query(
        "SELECT status,($3::date BETWEEN starts_on AND ends_on) AS date_valid FROM accounting_periods WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )
        .bind(principal.tenant_id)
        .bind(input.period_id)
        .bind(&input.effective_date)
        .fetch_optional(&mut *tx)
        .await;
    let period = match period {
        Ok(Some(row)) => row,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "accounting period not found");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "accounting period unavailable",
            );
        }
    };
    if period.get::<String, _>("status") != "OPEN" || !period.get::<bool, _>("date_valid") {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "accounting period is closed or date is outside period",
        );
    }

    let accounts = sqlx::query(
        "SELECT id,account_type FROM accounts WHERE tenant_id=$1 AND id = ANY($2) AND is_active=true FOR UPDATE"
    )
        .bind(principal.tenant_id)
        .bind({
            let mut ids = vec![input.debit_account_id, input.credit_account_id];
            if let Some(id) = input.tax_account_id { ids.push(id); }
            ids
        })
        .fetch_all(&mut *tx)
        .await;
    let accounts = match accounts {
        Ok(rows) => rows,
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "ledger accounts unavailable",
            );
        }
    };
    let account_type = |id: Uuid| {
        accounts
            .iter()
            .find(|r| r.get::<Uuid, _>("id") == id)
            .map(|r| r.get::<String, _>("account_type"))
    };
    if !debit_types
        .iter()
        .any(|t| account_type(input.debit_account_id).as_deref() == Some(*t))
        || account_type(input.credit_account_id).as_deref() != Some(credit_type)
        || (tax_is_positive
            && tax_account_id.and_then(&account_type).as_deref()
                != Some(if sales { "LIABILITY" } else { "ASSET" }))
        || input.debit_account_id == input.credit_account_id
        || tax_account_id == Some(input.debit_account_id)
        || tax_account_id == Some(input.credit_account_id)
    {
        return domain::error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ledger accounts are inactive, duplicated, or have incompatible account types",
        );
    }

    let journal_id = Uuid::new_v4();
    let journal_number = format!("AUTO-{}", journal_id.simple());
    let description = if sales {
        "Sales invoice posting"
    } else {
        "Supplier invoice posting"
    };
    if sqlx::query(
        "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8)"
    )
        .bind(journal_id).bind(principal.tenant_id).bind(input.period_id).bind(principal.user_id)
        .bind(&journal_number).bind(&input.effective_date).bind(description).bind(&currency)
        .execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "journal header could not be created");
    }

    let mut lines: Vec<(Uuid, &str, &str)> = Vec::new();
    if sales {
        lines.push((input.debit_account_id, &total_amount, "0"));
        lines.push((input.credit_account_id, "0", &subtotal));
        if tax_is_positive && let Some(tax_account_id) = tax_account_id {
            lines.push((tax_account_id, "0", &tax_amount));
        }
    } else {
        lines.push((input.debit_account_id, &subtotal, "0"));
        if tax_is_positive && let Some(tax_account_id) = tax_account_id {
            lines.push((tax_account_id, &tax_amount, "0"));
        }
        lines.push((input.credit_account_id, "0", &total_amount));
    }
    for (index, (account_id, debit, credit)) in lines.iter().enumerate() {
        if sqlx::query(
            "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,description,debit,credit) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric)"
        )
            .bind(Uuid::new_v4()).bind(principal.tenant_id).bind(journal_id).bind(account_id)
            .bind((index + 1) as i32).bind(description).bind(debit).bind(credit)
            .execute(&mut *tx).await.is_err()
        {
            return domain::error_response(StatusCode::CONFLICT, "journal line rejected by ledger constraints");
        }
    }
    if sqlx::query("UPDATE journal_entries SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'")
        .bind(principal.tenant_id).bind(journal_id).execute(&mut *tx).await.is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "balanced journal validation failed");
    }
    let update_sql = format!(
        "UPDATE {table} SET status='POSTED',posted_journal_id=$3 WHERE tenant_id=$1 AND id=$2 AND status='DRAFT'"
    );
    if !sqlx::query(sqlx::AssertSqlSafe(update_sql.as_str()))
        .bind(principal.tenant_id)
        .bind(invoice_id)
        .bind(journal_id)
        .execute(&mut *tx)
        .await
        .map(|r| r.rows_affected() == 1)
        .unwrap_or(false)
    {
        return domain::error_response(StatusCode::CONFLICT, "invoice state transition failed");
    }
    let body: Value = json!({
        "invoice_id": invoice_id,
        "status": "POSTED",
        "journal_id": journal_id,
        "journal_number": journal_number,
        "currency": currency,
        "total_amount": total_amount
    });
    if domain::audit(
        &mut tx,
        principal.tenant_id,
        principal.user_id,
        "invoice.posted",
        entity,
        invoice_id,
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
    if let Err(commit_err) = tx.commit().await {
        eprintln!("invoice post commit failed: {commit_err:?}");
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::http::Method;
    use serde_json::json;
    use sqlx::PgPool;

    struct SalesFixture {
        tenant: Uuid,
        user: Uuid,
        period: Uuid,
        customer: Uuid,
        item: Uuid,
        ar: Uuid,
        revenue: Uuid,
        tax: Uuid,
        expense: Uuid,
    }

    struct SupplierFixture {
        tenant: Uuid,
        user: Uuid,
        period: Uuid,
        supplier: Uuid,
        item: Uuid,
        expense: Uuid,
        tax_asset: Uuid,
        ap: Uuid,
    }

    struct SupplierDraft<'a> {
        po_id: Option<Uuid>,
        number: &'a str,
        subtotal: &'a str,
        tax: &'a str,
        lines: &'a [(Uuid, Option<Uuid>, &'a str, &'a str)],
    }

    async fn seed_account(
        admin: &PgPool,
        tenant: Uuid,
        code: &str,
        account_type: &str,
        normal_balance: &str,
        is_active: bool,
    ) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounts(id,tenant_id,code,name,account_type,normal_balance,is_active) \
             VALUES($1,$2,$3,$3,$4,$5,$6) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(code)
        .bind(account_type)
        .bind(normal_balance)
        .bind(is_active)
        .fetch_one(admin)
        .await
        .expect("seed ledger account")
    }

    async fn seed_period(
        admin: &PgPool,
        tenant: Uuid,
        starts_on: &str,
        ends_on: &str,
        status: &str,
    ) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on,status) \
             VALUES($1,$2,'Test Period',$3::date,$4::date,$5) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(starts_on)
        .bind(ends_on)
        .bind(status)
        .fetch_one(admin)
        .await
        .expect("seed accounting period")
    }

    async fn seed_sales_fixture(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        period_status: &str,
    ) -> SalesFixture {
        let period = seed_period(admin, tenant, "2027-01-01", "2027-12-31", period_status).await;
        let customer = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,'CUST-1','Customer One') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed customer");
        let item = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,'SKU-1','Item One','EA') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed inventory item");
        let ar = seed_account(admin, tenant, "1100", "ASSET", "DEBIT", true).await;
        let revenue = seed_account(admin, tenant, "4000", "REVENUE", "CREDIT", true).await;
        let tax = seed_account(admin, tenant, "2100", "LIABILITY", "CREDIT", true).await;
        let expense = seed_account(admin, tenant, "5000", "EXPENSE", "DEBIT", true).await;
        SalesFixture {
            tenant,
            user,
            period,
            customer,
            item,
            ar,
            revenue,
            tax,
            expense,
        }
    }

    async fn seed_supplier_fixture(admin: &PgPool, tenant: Uuid, user: Uuid) -> SupplierFixture {
        let period = seed_period(admin, tenant, "2027-01-01", "2027-12-31", "OPEN").await;
        let supplier = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,'SUP-1','Supplier One') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed supplier");
        let item = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,'SKU-S1','Stock Item','EA') RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("seed supplier item");
        let expense = seed_account(admin, tenant, "5000", "EXPENSE", "DEBIT", true).await;
        let tax_asset = seed_account(admin, tenant, "1300", "ASSET", "DEBIT", true).await;
        let ap = seed_account(admin, tenant, "2000", "LIABILITY", "CREDIT", true).await;
        SupplierFixture {
            tenant,
            user,
            period,
            supplier,
            item,
            expense,
            tax_asset,
            ap,
        }
    }

    async fn seed_sales_draft(
        admin: &PgPool,
        ctx: &SalesFixture,
        number: &str,
        subtotal: &str,
        tax: &str,
        lines: &[(i32, &str, &str)],
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO sales_invoices(id,tenant_id,customer_id,invoice_number,subtotal,tax_amount,total_amount,created_by) \
             VALUES($1,$2,$3,$4,$5::numeric,$6::numeric,$5::numeric+$6::numeric,$7)",
        )
        .bind(id)
        .bind(ctx.tenant)
        .bind(ctx.customer)
        .bind(number)
        .bind(subtotal)
        .bind(tax)
        .bind(ctx.user)
        .execute(admin)
        .await
        .expect("seed draft sales invoice header");
        for &(line_number, quantity, unit_price) in lines {
            sqlx::query(
                "INSERT INTO sales_invoice_lines(id,tenant_id,invoice_id,line_number,item_id,quantity,unit_price,line_total) \
                 VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$6::numeric*$7::numeric)",
            )
            .bind(Uuid::new_v4())
            .bind(ctx.tenant)
            .bind(id)
            .bind(line_number)
            .bind(ctx.item)
            .bind(quantity)
            .bind(unit_price)
            .execute(admin)
            .await
            .expect("seed draft sales invoice line");
        }
        id
    }

    async fn seed_po(admin: &PgPool, ctx: &SupplierFixture, order_number: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO purchase_orders(id,tenant_id,supplier_id,order_number,currency,status,created_by) \
             VALUES($1,$2,$3,$4,'MMK','APPROVED',$5) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(ctx.tenant)
        .bind(ctx.supplier)
        .bind(order_number)
        .bind(ctx.user)
        .fetch_one(admin)
        .await
        .expect("seed approved purchase order")
    }

    async fn seed_po_line(
        admin: &PgPool,
        ctx: &SupplierFixture,
        po_id: Uuid,
        received: &str,
        price: &str,
    ) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO purchase_order_lines(id,tenant_id,purchase_order_id,line_number,item_id,quantity_ordered,quantity_received,unit_price) \
             VALUES($1,$2,$3,1,$4,GREATEST($5::numeric,10::numeric),$5::numeric,$6::numeric) RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(ctx.tenant)
        .bind(po_id)
        .bind(ctx.item)
        .bind(received)
        .bind(price)
        .fetch_one(admin)
        .await
        .expect("seed purchase order line")
    }

    async fn seed_supplier_draft(
        admin: &PgPool,
        ctx: &SupplierFixture,
        draft: &SupplierDraft<'_>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO supplier_invoices(id,tenant_id,supplier_id,purchase_order_id,invoice_number,subtotal,tax_amount,total_amount,created_by) \
             VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$6::numeric+$7::numeric,$8)",
        )
        .bind(id)
        .bind(ctx.tenant)
        .bind(ctx.supplier)
        .bind(draft.po_id)
        .bind(draft.number)
        .bind(draft.subtotal)
        .bind(draft.tax)
        .bind(ctx.user)
        .execute(admin)
        .await
        .expect("seed draft supplier invoice header");
        for (index, &(item_id, po_line_id, quantity, unit_price)) in draft.lines.iter().enumerate()
        {
            sqlx::query(
                "INSERT INTO supplier_invoice_lines(id,tenant_id,invoice_id,line_number,item_id,purchase_order_line_id,quantity,unit_price,line_total) \
                 VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$7::numeric*$8::numeric)",
            )
            .bind(Uuid::new_v4())
            .bind(ctx.tenant)
            .bind(id)
            .bind((index + 1) as i32)
            .bind(item_id)
            .bind(po_line_id)
            .bind(quantity)
            .bind(unit_price)
            .execute(admin)
            .await
            .expect("seed draft supplier invoice line");
        }
        id
    }

    fn post_body(period: Uuid, date: &str, debit: Uuid, credit: Uuid, tax: Option<Uuid>) -> Value {
        json!({
            "period_id": period,
            "effective_date": date,
            "debit_account_id": debit,
            "credit_account_id": credit,
            "tax_account_id": tax
        })
    }

    async fn invoice_state(
        admin: &PgPool,
        tenant: Uuid,
        id: Uuid,
        sales: bool,
    ) -> (String, Option<Uuid>) {
        if sales {
            sqlx::query_as(
                "SELECT status,posted_journal_id FROM sales_invoices WHERE tenant_id=$1 AND id=$2",
            )
            .bind(tenant)
            .bind(id)
            .fetch_one(admin)
            .await
            .expect("read sales invoice state")
        } else {
            sqlx::query_as(
                "SELECT status,posted_journal_id FROM supplier_invoices WHERE tenant_id=$1 AND id=$2",
            )
            .bind(tenant)
            .bind(id)
            .fetch_one(admin)
            .await
            .expect("read supplier invoice state")
        }
    }

    async fn journal_count(admin: &PgPool, tenant: Uuid) -> i64 {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM journal_entries WHERE tenant_id=$1",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("count tenant journals")
    }

    async fn posting_audit_count(admin: &PgPool, tenant: Uuid, entity_type: &str) -> i64 {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM audit_events WHERE tenant_id=$1 AND action='invoice.posted' AND entity_type=$2",
        )
        .bind(tenant)
        .bind(entity_type)
        .fetch_one(admin)
        .await
        .expect("count invoice posting audit events")
    }

    async fn idempotency_count(admin: &PgPool, tenant: Uuid) -> i64 {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM idempotency_keys WHERE tenant_id=$1",
        )
        .bind(tenant)
        .fetch_one(admin)
        .await
        .expect("count tenant idempotency keys")
    }

    fn assert_error(status: StatusCode, body: &Value, expected: StatusCode, detail: &str) {
        assert_eq!(
            status, expected,
            "unexpected status for detail {detail}: {body}"
        );
        assert_eq!(
            body["detail"],
            json!(detail),
            "unexpected error body: {body}"
        );
    }

    #[tokio::test]
    async fn sales_invoice_posting_creates_exact_balanced_journal_and_is_idempotent() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "inv-post-ok", &["sales.invoices.post"]).await;
        let ctx = seed_sales_fixture(&admin, who.tenant, who.user, "OPEN").await;
        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        crate::auth::test_select_issuer(&who.issuer).await;
        let inv = seed_sales_draft(
            &admin,
            &ctx,
            "SI-1001",
            "1000.00",
            "130.00",
            &[(1, "2", "300"), (2, "1", "400")],
        )
        .await;
        let uri = format!("/api/v1/sales/invoices/{inv}/post");
        let good = post_body(ctx.period, "2027-03-15", ctx.ar, ctx.revenue, Some(ctx.tax));

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            None,
            Some(good.clone()),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::BAD_REQUEST,
            "valid Idempotency-Key required",
        );
        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("short"),
            Some(good.clone()),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::BAD_REQUEST,
            "valid Idempotency-Key required",
        );

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-key-bad-date"),
            Some(post_body(
                ctx.period,
                "2027-3-5",
                ctx.ar,
                ctx.revenue,
                Some(ctx.tax),
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::BAD_REQUEST,
            "effective_date must use YYYY-MM-DD",
        );

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-key-no-period"),
            Some(post_body(
                Uuid::new_v4(),
                "2027-03-15",
                ctx.ar,
                ctx.revenue,
                Some(ctx.tax),
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::NOT_FOUND,
            "accounting period not found",
        );

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-key-date-oob"),
            Some(post_body(
                ctx.period,
                "2028-01-10",
                ctx.ar,
                ctx.revenue,
                Some(ctx.tax),
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "accounting period is closed or date is outside period",
        );

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-key-no-tax"),
            Some(post_body(
                ctx.period,
                "2027-03-15",
                ctx.ar,
                ctx.revenue,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "tax account is required when tax amount is positive",
        );

        for (key, debit, credit, tax) in [
            ("inv-key-dup-acct", ctx.ar, ctx.ar, Some(ctx.tax)),
            ("inv-key-wrong-rev", ctx.ar, ctx.expense, Some(ctx.tax)),
            ("inv-key-tax-dup", ctx.ar, ctx.revenue, Some(ctx.ar)),
            (
                "inv-key-bad-tax-type",
                ctx.ar,
                ctx.revenue,
                Some(ctx.expense),
            ),
        ] {
            let (status, body) = send_json(
                &app,
                Method::POST,
                &uri,
                &who.token,
                Some(key),
                Some(post_body(ctx.period, "2027-03-15", debit, credit, tax)),
            )
            .await;
            assert_error(
                status,
                &body,
                StatusCode::UNPROCESSABLE_ENTITY,
                "ledger accounts are inactive, duplicated, or have incompatible account types",
            );
        }

        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/sales/invoices/{}/post", Uuid::new_v4()),
            &who.token,
            Some("inv-key-no-invoice"),
            Some(good.clone()),
        )
        .await;
        assert_error(status, &body, StatusCode::NOT_FOUND, "invoice not found");

        // Every rejected attempt rolled back: no journal, audit row, idempotency claim, or state change.
        assert_eq!(
            invoice_state(&admin, who.tenant, inv, true).await,
            ("DRAFT".to_owned(), None)
        );
        assert_eq!(journal_count(&admin, who.tenant).await, 0);
        assert_eq!(
            posting_audit_count(&admin, who.tenant, "sales_invoice").await,
            0
        );
        assert_eq!(idempotency_count(&admin, who.tenant).await, 0);

        let (status, posted) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-post-sales-001"),
            Some(good.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "post failed: {posted}");
        assert_eq!(posted["status"], json!("POSTED"));
        assert_eq!(posted["invoice_id"], json!(inv));
        assert_eq!(posted["total_amount"], json!("1130.0000"));
        assert_eq!(posted["currency"], json!("MMK"));
        let journal_number = posted["journal_number"]
            .as_str()
            .expect("journal number string");
        assert!(journal_number.starts_with("AUTO-") && journal_number.len() == 37);
        let journal_id = Uuid::parse_str(posted["journal_id"].as_str().expect("journal id string"))
            .expect("parse journal id");

        assert_eq!(
            invoice_state(&admin, who.tenant, inv, true).await,
            ("POSTED".to_owned(), Some(journal_id))
        );
        let journal_row: (String, String, String, Uuid, bool) = sqlx::query_as(
            "SELECT status,currency,effective_date::text,period_id,(posted_at IS NOT NULL) FROM journal_entries WHERE tenant_id=$1 AND id=$2",
        )
        .bind(who.tenant)
        .bind(journal_id)
        .fetch_one(&admin)
        .await
        .expect("read posted journal header");
        assert_eq!(
            journal_row,
            (
                "POSTED".to_owned(),
                "MMK".to_owned(),
                "2027-03-15".to_owned(),
                ctx.period,
                true
            )
        );
        let lines: Vec<(i32, Uuid, String, String)> = sqlx::query_as(
            "SELECT line_number,account_id,debit::text,credit::text FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number",
        )
        .bind(who.tenant)
        .bind(journal_id)
        .fetch_all(&admin)
        .await
        .expect("read posted journal lines");
        assert_eq!(
            lines,
            vec![
                (1, ctx.ar, "1130.0000".to_owned(), "0.0000".to_owned()),
                (2, ctx.revenue, "0.0000".to_owned(), "1000.0000".to_owned()),
                (3, ctx.tax, "0.0000".to_owned(), "130.0000".to_owned()),
            ]
        );
        let audit_match = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM audit_events WHERE tenant_id=$1 AND actor_user_id=$2 AND action='invoice.posted' AND entity_type='sales_invoice' AND entity_id=$3 AND event_data->>'journal_id'=$4",
        )
        .bind(who.tenant)
        .bind(who.user)
        .bind(inv.to_string())
        .bind(journal_id.to_string())
        .fetch_one(&admin)
        .await
        .expect("verify audit event payload");
        assert_eq!(audit_match, 1);

        // Exact replay returns the stored 200 body without writing a second journal or audit row.
        let (status, replay) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-post-sales-001"),
            Some(good.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(replay, posted);

        let mut changed = good.clone();
        changed["effective_date"] = json!("2027-03-16");
        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-post-sales-001"),
            Some(changed),
        )
        .await;
        assert_error(status, &body, StatusCode::CONFLICT, "idempotency conflict");

        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("inv-post-sales-002"),
            Some(good),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::CONFLICT,
            "only an unposted draft invoice can be posted",
        );

        assert_eq!(journal_count(&admin, who.tenant).await, 1);
        assert_eq!(
            posting_audit_count(&admin, who.tenant, "sales_invoice").await,
            1
        );
        assert_eq!(idempotency_count(&admin, who.tenant).await, 1);

        who.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn sales_invoice_posting_rejects_period_line_and_account_violations_atomically() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "inv-post-val", &["sales.invoices.post"]).await;
        let closed_who = seed_identity(&admin, "inv-post-closed", &["sales.invoices.post"]).await;
        let ctx = seed_sales_fixture(&admin, who.tenant, who.user, "OPEN").await;
        let closed_ctx =
            seed_sales_fixture(&admin, closed_who.tenant, closed_who.user, "CLOSED").await;
        let inactive_rev =
            seed_account(&admin, who.tenant, "4999", "REVENUE", "CREDIT", false).await;

        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        crate::auth::test_select_issuer(&who.issuer).await;
        let no_lines = seed_sales_draft(&admin, &ctx, "SI-NOLINE", "100", "0", &[]).await;
        let short_lines =
            seed_sales_draft(&admin, &ctx, "SI-SHORT", "100", "0", &[(1, "1", "90")]).await;
        let zero_total =
            seed_sales_draft(&admin, &ctx, "SI-ZERO", "0", "0", &[(1, "2", "0")]).await;
        let clean =
            seed_sales_draft(&admin, &ctx, "SI-CLEAN", "200", "0", &[(1, "2", "100")]).await;

        for (invoice, key) in [
            (no_lines, "inv-val-nolines"),
            (short_lines, "inv-val-short"),
        ] {
            let (status, body) = send_json(
                &app,
                Method::POST,
                &format!("/api/v1/sales/invoices/{invoice}/post"),
                &who.token,
                Some(key),
                Some(post_body(
                    ctx.period,
                    "2027-03-15",
                    ctx.ar,
                    ctx.revenue,
                    None,
                )),
            )
            .await;
            assert_error(
                status,
                &body,
                StatusCode::UNPROCESSABLE_ENTITY,
                "invoice lines must exist and sum exactly to the invoice subtotal",
            );
        }

        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/sales/invoices/{zero_total}/post"),
            &who.token,
            Some("inv-val-zero"),
            Some(post_body(
                ctx.period,
                "2027-03-15",
                ctx.ar,
                ctx.revenue,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice subtotal and tax must be non-negative and sum exactly to a positive total",
        );

        for (key, debit, credit) in [
            ("inv-val-inactive", ctx.ar, inactive_rev),
            ("inv-val-foreign-acct", closed_ctx.ar, ctx.revenue),
        ] {
            let (status, body) = send_json(
                &app,
                Method::POST,
                &format!("/api/v1/sales/invoices/{clean}/post"),
                &who.token,
                Some(key),
                Some(post_body(ctx.period, "2027-03-15", debit, credit, None)),
            )
            .await;
            assert_error(
                status,
                &body,
                StatusCode::UNPROCESSABLE_ENTITY,
                "ledger accounts are inactive, duplicated, or have incompatible account types",
            );
        }

        // Another tenant's period is invisible (404, not usable).
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/sales/invoices/{clean}/post"),
            &who.token,
            Some("inv-val-foreign-period"),
            Some(post_body(
                closed_ctx.period,
                "2027-03-15",
                ctx.ar,
                ctx.revenue,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::NOT_FOUND,
            "accounting period not found",
        );

        // Foreign invoice id is invisible under caller tenant scope.
        let foreign_draft = seed_sales_draft(
            &admin,
            &closed_ctx,
            "SI-FOREIGN",
            "100",
            "0",
            &[(1, "1", "100")],
        )
        .await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/sales/invoices/{foreign_draft}/post"),
            &who.token,
            Some("inv-val-foreign-inv"),
            Some(post_body(
                ctx.period,
                "2027-03-15",
                ctx.ar,
                ctx.revenue,
                None,
            )),
        )
        .await;
        assert_error(status, &body, StatusCode::NOT_FOUND, "invoice not found");

        // CLOSED period owned by the caller still rejects posting with 422.
        let closed_draft = seed_sales_draft(
            &admin,
            &closed_ctx,
            "SI-IN-CLOSED",
            "100",
            "0",
            &[(1, "1", "100")],
        )
        .await;
        crate::auth::test_select_issuer(&closed_who.issuer).await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/sales/invoices/{closed_draft}/post"),
            &closed_who.token,
            Some("inv-val-closed-per"),
            Some(post_body(
                closed_ctx.period,
                "2027-03-15",
                closed_ctx.ar,
                closed_ctx.revenue,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "accounting period is closed or date is outside period",
        );

        for invoice in [no_lines, short_lines, zero_total, clean] {
            assert_eq!(
                invoice_state(&admin, who.tenant, invoice, true).await,
                ("DRAFT".to_owned(), None)
            );
        }
        assert_eq!(
            invoice_state(&admin, closed_who.tenant, closed_draft, true).await,
            ("DRAFT".to_owned(), None)
        );
        assert_eq!(journal_count(&admin, who.tenant).await, 0);
        assert_eq!(journal_count(&admin, closed_who.tenant).await, 0);

        who.finish().await;
        closed_who.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn supplier_invoice_three_way_match_enforces_price_and_cumulative_receipt_quantity() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "sup-match", &["finance.supplier_invoices.post"]).await;
        let ctx = seed_supplier_fixture(&admin, who.tenant, who.user).await;

        let po_full = seed_po(&admin, &ctx, "PO-100").await;
        let line_full = seed_po_line(&admin, &ctx, po_full, "10", "50").await;
        let po_partial = seed_po(&admin, &ctx, "PO-200").await;
        let line_partial = seed_po_line(&admin, &ctx, po_partial, "4", "50").await;

        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });
        crate::auth::test_select_issuer(&who.issuer).await;

        let match_detail = "supplier invoice failed PO, accepted-receipt, item, price or remaining-quantity matching";

        // Unit price 55 differs from approved PO price 50 (no tolerance).
        let price_draft = SupplierDraft {
            po_id: Some(po_full),
            number: "PI-PRICE",
            subtotal: "110",
            tax: "0",
            lines: &[(ctx.item, Some(line_full), "2", "55")],
        };
        let price_inv = seed_supplier_draft(&admin, &ctx, &price_draft).await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/finance/supplier-invoices/{price_inv}/post"),
            &who.token,
            Some("sup-price-0001"),
            Some(post_body(
                ctx.period,
                "2027-05-10",
                ctx.expense,
                ctx.ap,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            match_detail,
        );

        // Quantity 5 exceeds accepted receipt 4 on PO-200.
        let over_qty = SupplierDraft {
            po_id: Some(po_partial),
            number: "PI-OVER-QTY",
            subtotal: "250",
            tax: "0",
            lines: &[(ctx.item, Some(line_partial), "5", "50")],
        };
        let over_qty_inv = seed_supplier_draft(&admin, &ctx, &over_qty).await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/finance/supplier-invoices/{over_qty_inv}/post"),
            &who.token,
            Some("sup-overqty-001"),
            Some(post_body(
                ctx.period,
                "2027-05-10",
                ctx.expense,
                ctx.ap,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            match_detail,
        );

        // A PO-backed invoice line missing purchase_order_line_id is rejected by three-way match.
        let unmapped = SupplierDraft {
            po_id: Some(po_full),
            number: "PI-UNMAPPED",
            subtotal: "50",
            tax: "0",
            lines: &[(ctx.item, None, "1", "50")],
        };
        let unmapped_inv = seed_supplier_draft(&admin, &ctx, &unmapped).await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/finance/supplier-invoices/{unmapped_inv}/post"),
            &who.token,
            Some("sup-unmapped-01"),
            Some(post_body(
                ctx.period,
                "2027-05-10",
                ctx.expense,
                ctx.ap,
                None,
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            match_detail,
        );

        // Cumulative receipt consumption: 10 received -> 6 posts, +5 fails, +4 posts, +1 fails.
        // The failed 5-unit draft must NOT consume remaining PO capacity.
        for (number, qty, subtotal, key, expected) in [
            ("PI-CUM-A", "6", "300", "sup-cum-a-0001", StatusCode::OK),
            (
                "PI-CUM-B",
                "5",
                "250",
                "sup-cum-b-0001",
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            ("PI-CUM-C", "4", "200", "sup-cum-c-0001", StatusCode::OK),
            (
                "PI-CUM-D",
                "1",
                "50",
                "sup-cum-d-0001",
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ] {
            let draft = SupplierDraft {
                po_id: Some(po_full),
                number,
                subtotal,
                tax: "0",
                lines: &[(ctx.item, Some(line_full), qty, "50")],
            };
            let invoice = seed_supplier_draft(&admin, &ctx, &draft).await;
            let (status, body) = send_json(
                &app,
                Method::POST,
                &format!("/api/v1/finance/supplier-invoices/{invoice}/post"),
                &who.token,
                Some(key),
                Some(post_body(
                    ctx.period,
                    "2027-05-11",
                    ctx.expense,
                    ctx.ap,
                    None,
                )),
            )
            .await;
            assert_eq!(status, expected, "unexpected status for {number}: {body}");
            if expected == StatusCode::OK {
                assert_eq!(body["status"], json!("POSTED"));
                assert_eq!(body["total_amount"], json!(format!("{subtotal}.0000")));
                if number == "PI-CUM-C" {
                    let journal_id =
                        Uuid::parse_str(body["journal_id"].as_str().expect("journal id string"))
                            .expect("parse journal id");
                    let lines: Vec<(i32, Uuid, String, String)> = sqlx::query_as(
                        "SELECT line_number,account_id,debit::text,credit::text FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number",
                    )
                    .bind(who.tenant)
                    .bind(journal_id)
                    .fetch_all(&admin)
                    .await
                    .expect("read PI-CUM-C journal lines");
                    assert_eq!(
                        lines,
                        vec![
                            (1, ctx.expense, "200.0000".to_owned(), "0.0000".to_owned()),
                            (2, ctx.ap, "0.0000".to_owned(), "200.0000".to_owned()),
                        ]
                    );
                }
            } else {
                assert_error(status, &body, expected, match_detail);
                assert_eq!(
                    invoice_state(&admin, who.tenant, invoice, false).await,
                    ("DRAFT".to_owned(), None)
                );
            }
        }

        for rejected in [price_inv, over_qty_inv, unmapped_inv] {
            assert_eq!(
                invoice_state(&admin, who.tenant, rejected, false).await,
                ("DRAFT".to_owned(), None)
            );
        }
        assert_eq!(journal_count(&admin, who.tenant).await, 2);
        assert_eq!(
            posting_audit_count(&admin, who.tenant, "supplier_invoice").await,
            2
        );

        who.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn supplier_invoice_non_po_tax_posting_uses_exact_tax_and_liability_lines() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let who = seed_identity(&admin, "sup-nonpo", &["finance.supplier_invoices.post"]).await;
        let denied = seed_identity(&admin, "sup-nonpo-denied", &[]).await;
        let ctx = seed_supplier_fixture(&admin, who.tenant, who.user).await;
        let other_liability =
            seed_account(&admin, who.tenant, "2200", "LIABILITY", "CREDIT", true).await;

        let draft = SupplierDraft {
            po_id: None,
            number: "PI-NONPO-TAX",
            subtotal: "200",
            tax: "20",
            lines: &[(ctx.item, None, "2", "100")],
        };
        let invoice = seed_supplier_draft(&admin, &ctx, &draft).await;
        let app = Router::new()
            .nest("/api/v1", routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });
        let uri = format!("/api/v1/finance/supplier-invoices/{invoice}/post");

        // Missing permission is denied before touching state (and warms `denied`'s JWKS server).
        crate::auth::test_select_issuer(&denied.issuer).await;
        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &denied.token,
            Some("sup-denied-0001"),
            Some(post_body(
                ctx.period,
                "2027-04-10",
                ctx.expense,
                ctx.ap,
                Some(ctx.tax_asset),
            )),
        )
        .await;
        assert_error(status, &body, StatusCode::FORBIDDEN, "authorization failed");

        crate::auth::test_select_issuer(&who.issuer).await;
        // Supplier input-tax account must be an ASSET account (LIABILITY is rejected).
        let (status, body) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("sup-wrong-tax-acct"),
            Some(post_body(
                ctx.period,
                "2027-04-10",
                ctx.expense,
                ctx.ap,
                Some(other_liability),
            )),
        )
        .await;
        assert_error(
            status,
            &body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ledger accounts are inactive, duplicated, or have incompatible account types",
        );
        assert_eq!(
            invoice_state(&admin, who.tenant, invoice, false).await,
            ("DRAFT".to_owned(), None)
        );

        let (status, posted) = send_json(
            &app,
            Method::POST,
            &uri,
            &who.token,
            Some("sup-nonpo-tax-01"),
            Some(post_body(
                ctx.period,
                "2027-04-10",
                ctx.expense,
                ctx.ap,
                Some(ctx.tax_asset),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "supplier post failed: {posted}");
        assert_eq!(posted["total_amount"], json!("220.0000"));
        let journal_id = Uuid::parse_str(posted["journal_id"].as_str().expect("journal id string"))
            .expect("parse journal id");
        assert_eq!(
            invoice_state(&admin, who.tenant, invoice, false).await,
            ("POSTED".to_owned(), Some(journal_id))
        );
        let lines: Vec<(i32, Uuid, String, String)> = sqlx::query_as(
            "SELECT line_number,account_id,debit::text,credit::text FROM journal_lines WHERE tenant_id=$1 AND journal_id=$2 ORDER BY line_number",
        )
        .bind(who.tenant)
        .bind(journal_id)
        .fetch_all(&admin)
        .await
        .expect("read supplier journal lines");
        assert_eq!(
            lines,
            vec![
                (1, ctx.expense, "200.0000".to_owned(), "0.0000".to_owned()),
                (2, ctx.tax_asset, "20.0000".to_owned(), "0.0000".to_owned()),
                (3, ctx.ap, "0.0000".to_owned(), "220.0000".to_owned()),
            ]
        );
        assert_eq!(
            posting_audit_count(&admin, who.tenant, "supplier_invoice").await,
            1
        );

        who.finish().await;
        denied.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

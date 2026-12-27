use std::collections::BTreeMap;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Column, PgPool, Row};
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
struct InvoiceLine {
    item_id: Uuid,
    purchase_order_line_id: Option<Uuid>,
    description: Option<String>,
    quantity: String,
    unit_price: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct SalesInvoiceInput {
    customer_id: Uuid,
    sales_order_id: Option<Uuid>,
    invoice_number: String,
    currency: Option<String>,
    subtotal: String,
    tax_amount: Option<String>,
    due_date: Option<String>,
    lines: Vec<InvoiceLine>,
}
#[derive(Debug, Deserialize, Serialize)]
struct SupplierInvoiceInput {
    supplier_id: Uuid,
    purchase_order_id: Option<Uuid>,
    invoice_number: String,
    currency: Option<String>,
    subtotal: String,
    tax_amount: Option<String>,
    due_date: Option<String>,
    lines: Vec<InvoiceLine>,
}
#[derive(Debug, Deserialize, Serialize)]
struct ReceiptInput {
    customer_id: Uuid,
    receipt_number: String,
    currency: Option<String>,
    amount: String,
    received_on: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct SupplierPaymentInput {
    supplier_id: Uuid,
    payment_number: String,
    currency: Option<String>,
    amount: String,
    paid_on: String,
}

fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}
fn decimal(v: &str, positive: bool) -> bool {
    if v.is_empty() || v.starts_with('-') || v.starts_with('+') {
        return false;
    }
    let mut p = v.split('.');
    let w = p.next().unwrap_or_default();
    let f = p.next();
    if p.next().is_some()
        || w.is_empty()
        || w.len() > 16
        || !w.bytes().all(|b| b.is_ascii_digit())
        || f.is_some_and(|x| x.is_empty() || x.len() > 4 || !x.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    !positive || w.bytes().any(|b| b != b'0') || f.is_some_and(|x| x.bytes().any(|b| b != b'0'))
}
fn currency(v: Option<&str>) -> Option<String> {
    let c = v.unwrap_or("MMK").to_uppercase();
    (c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase())).then_some(c)
}
fn invoice_source_state_valid(table: &str, status: &str) -> bool {
    match table {
        "sales_invoices" => status == "CONFIRMED",
        "supplier_invoices" => matches!(status, "APPROVED" | "PARTIALLY_RECEIVED" | "RECEIVED"),
        _ => false,
    }
}
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/sales/invoices",
            get(list_sales_invoices).post(create_sales_invoice),
        )
        .route(
            "/finance/customer-receipts",
            get(list_customer_receipts).post(create_customer_receipt),
        )
        .route(
            "/finance/supplier-invoices",
            get(list_supplier_invoices).post(create_supplier_invoice),
        )
        .route(
            "/finance/supplier-payments",
            get(list_supplier_payments).post(create_supplier_payment),
        )
}

struct InvoiceCreate<'a> {
    pool: &'a PgPool,
    principal: &'a crate::auth::Principal,
    tenant: Uuid,
    permission: &'a str,
    idempotency_key: &'a str,
    table: &'static str,
    party_column: &'static str,
    party: Uuid,
    source_column: &'static str,
    source: Option<Uuid>,
    number: &'a str,
    currency: String,
    subtotal: &'a str,
    tax: &'a str,
    due: Option<&'a str>,
    lines: &'a [InvoiceLine],
}

async fn create_invoice(input: InvoiceCreate<'_>) -> Result<(u16, Value), StatusCode> {
    let InvoiceCreate {
        pool,
        principal,
        tenant,
        permission,
        idempotency_key: idem,
        table,
        party_column,
        party,
        source_column,
        source,
        number,
        currency: curr,
        subtotal,
        tax,
        due,
        lines,
    } = input;
    let p = domain::authorize_principal(principal, permission)?;
    let mut tx = domain::begin_tenant(pool, tenant).await?;
    let req = json!({"table":table,"party":party,"source":source,"number":number,"currency":curr,"subtotal":subtotal,"tax":tax,"due":due,"lines":lines});
    let claim = domain::claim_idempotency(&mut tx, tenant, idem, &req).await?;
    if let IdempotencyResult::Replay(s, b) = claim {
        return Ok((s, b));
    }
    let IdempotencyResult::New(iid) = claim else {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    };
    if table == "sales_invoices"
        && lines
            .iter()
            .any(|line| line.purchase_order_line_id.is_some())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if table == "supplier_invoices"
        && source.is_none()
        && lines
            .iter()
            .any(|line| line.purchase_order_line_id.is_some())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(source_id) = source {
        let source_sql = match table {
            "sales_invoices" => {
                "SELECT customer_id AS party_id,currency,status FROM sales_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
            }
            "supplier_invoices" => {
                "SELECT supplier_id AS party_id,currency,status FROM purchase_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
            }
            _ => return Err(StatusCode::INTERNAL_SERVER_ERROR),
        };
        let source_row = sqlx::query(source_sql)
            .bind(tenant)
            .bind(source_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
        let source_party: Uuid = source_row.get("party_id");
        let source_currency: String = source_row.get("currency");
        let source_status: String = source_row.get("status");
        if source_party != party
            || source_currency != curr
            || !invoice_source_state_valid(table, &source_status)
        {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        if table == "sales_invoices" {
            // Locking the source order above serializes invoice creation for this
            // order. Reserve quantities in existing DRAFT/POSTED invoices, and
            // ignore VOID invoices, so concurrent drafts cannot over-invoice it.
            let mut requested_by_item: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
            for line in lines {
                requested_by_item
                    .entry(line.item_id)
                    .or_default()
                    .push(line.quantity.clone());
            }

            for (item_id, requested_quantities) in requested_by_item {
                let quantities = sqlx::query(
                    "SELECT
                        COALESCE((
                            SELECT SUM(quantity)
                            FROM sales_order_lines
                            WHERE tenant_id=$1 AND sales_order_id=$2 AND item_id=$3
                        ), 0)::text AS ordered_quantity,
                        COALESCE((
                            SELECT SUM(invoice_line.quantity)
                            FROM sales_invoice_lines AS invoice_line
                            JOIN sales_invoices AS invoice
                              ON invoice.tenant_id=invoice_line.tenant_id
                             AND invoice.id=invoice_line.invoice_id
                            WHERE invoice.tenant_id=$1
                              AND invoice.sales_order_id=$2
                              AND invoice.status <> 'VOID'
                              AND invoice_line.item_id=$3
                        ), 0)::text AS invoiced_quantity",
                )
                .bind(tenant)
                .bind(source_id)
                .bind(item_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

                let within_order_quantity = sqlx::query_scalar::<_, bool>(
                    "SELECT COALESCE((
                        SELECT SUM(requested.quantity::numeric)
                        FROM unnest($1::text[]) AS requested(quantity)
                    ), 0) <= $2::numeric - $3::numeric",
                )
                .bind(&requested_quantities)
                .bind(quantities.get::<String, _>("ordered_quantity"))
                .bind(quantities.get::<String, _>("invoiced_quantity"))
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

                if !within_order_quantity {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
            }
        }
        if table == "sales_invoices" {
            for line in lines {
                let belongs = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM sales_order_lines WHERE tenant_id=$1 AND sales_order_id=$2 AND item_id=$3)",
                )
                .bind(tenant)
                .bind(source_id)
                .bind(line.item_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

                if !belongs {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
            }
        }
        if table == "supplier_invoices" {
            for line in lines {
                if let Some(source_line_id) = line.purchase_order_line_id {
                    let belongs=sqlx::query_scalar::<_,bool>(
                        "SELECT EXISTS(SELECT 1 FROM purchase_order_lines WHERE tenant_id=$1 AND id=$2 AND purchase_order_id=$3 AND item_id=$4)"
                    ).bind(tenant).bind(source_line_id).bind(source_id).bind(line.item_id).fetch_one(&mut *tx).await
                        .map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
                    if !belongs {
                        return Err(StatusCode::UNPROCESSABLE_ENTITY);
                    }
                }
            }
        }
    }
    if table == "sales_invoices" && source.is_none() {
        let total = sqlx::query_scalar::<_, String>("SELECT ($1::numeric + $2::numeric)::text")
            .bind(subtotal)
            .bind(tax)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        crate::credit::ensure_credit_available(&mut tx, tenant, party, &total, &curr).await?;
    }
    let id = Uuid::new_v4();
    let sql = format!(
        "INSERT INTO {table}(id,tenant_id,{party_column},{source_column},invoice_number,currency,subtotal,tax_amount,total_amount,due_date,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$7::numeric+$8::numeric,$9::date,$10)"
    );
    if sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .bind(tenant)
        .bind(party)
        .bind(source)
        .bind(number.trim())
        .bind(&curr)
        .bind(subtotal)
        .bind(tax)
        .bind(due)
        .bind(p.user_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return Err(StatusCode::CONFLICT);
    }
    let line_table = if table == "sales_invoices" {
        "sales_invoice_lines"
    } else {
        "supplier_invoice_lines"
    };
    for (i, line) in lines.iter().enumerate() {
        let q = format!(
            "INSERT INTO {line_table}(id,tenant_id,invoice_id,line_number,item_id,purchase_order_line_id,description,quantity,unit_price,line_total) VALUES($1,$2,$3,$4,$5,$6,$7,$8::numeric,$9::numeric,$8::numeric*$9::numeric)"
        );
        if table == "sales_invoices" {
            let q = q.replace(",purchase_order_line_id", "").replace(
                ",$6,$7,$8::numeric,$9::numeric,$8::numeric*$9::numeric",
                ",$6,$7::numeric,$8::numeric,$7::numeric*$8::numeric",
            );
            if sqlx::query(sqlx::AssertSqlSafe(q.as_str()))
                .bind(Uuid::new_v4())
                .bind(tenant)
                .bind(id)
                .bind((i + 1) as i32)
                .bind(line.item_id)
                .bind(line.description.as_deref().unwrap_or(""))
                .bind(&line.quantity)
                .bind(&line.unit_price)
                .execute(&mut *tx)
                .await
                .is_err()
            {
                return Err(StatusCode::BAD_REQUEST);
            }
        } else if sqlx::query(sqlx::AssertSqlSafe(q.as_str()))
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(id)
            .bind((i + 1) as i32)
            .bind(line.item_id)
            .bind(line.purchase_order_line_id)
            .bind(line.description.as_deref().unwrap_or(""))
            .bind(&line.quantity)
            .bind(&line.unit_price)
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let line_sum=sqlx::query_scalar::<_,String>(sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(line_total),0)::text FROM {line_table} WHERE tenant_id=$1 AND invoice_id=$2"))).bind(tenant).bind(id).fetch_one(&mut *tx).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let matches = sqlx::query_scalar::<_, bool>("SELECT $1::numeric = $2::numeric")
        .bind(&line_sum)
        .bind(subtotal)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !matches {
        return Err(StatusCode::BAD_REQUEST);
    }
    let body = json!({"id":id,"invoice_number":number.trim(),"status":"DRAFT","subtotal":subtotal,"tax_amount":tax,"total_amount":(sqlx::query_scalar::<_,String>("SELECT ($1::numeric+$2::numeric)::text").bind(subtotal).bind(tax).fetch_one(&mut *tx).await).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?,"line_count":lines.len()});
    domain::audit(
        &mut tx,
        tenant,
        p.user_id,
        "invoice.draft_created",
        table,
        id,
        body.clone(),
    )
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::complete_idempotency(&mut tx, iid, 201, body.clone())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    tx.commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((201, body))
}

async fn create_sales_invoice(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<SalesInvoiceInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "sales.invoices.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let curr = match currency(i.currency.as_deref()) {
        Some(v) => v,
        None => return domain::error_response(StatusCode::BAD_REQUEST, "invalid currency"),
    };
    let tax = i.tax_amount.as_deref().unwrap_or("0");
    if i.invoice_number.trim().is_empty()
        || i.invoice_number.trim().chars().count() > 48
        || i.lines.is_empty()
        || i.lines.len() > 500
        || !decimal(&i.subtotal, true)
        || !decimal(tax, false)
        || i.lines.iter().any(|line| {
            !decimal(&line.quantity, true)
                || !decimal(&line.unit_price, false)
                || line
                    .description
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 255)
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "invalid invoice number, totals or lines",
        );
    }
    match create_invoice(InvoiceCreate {
        pool: &pool,
        principal: &p,
        tenant: p.tenant_id,
        permission: "sales.invoices.create",
        idempotency_key: idem,
        table: "sales_invoices",
        party_column: "customer_id",
        party: i.customer_id,
        source_column: "sales_order_id",
        source: i.sales_order_id,
        number: &i.invoice_number,
        currency: curr,
        subtotal: &i.subtotal,
        tax,
        due: i.due_date.as_deref(),
        lines: &i.lines,
    })
    .await
    {
        Ok((s, b)) => (
            StatusCode::from_u16(s).unwrap_or(StatusCode::CREATED),
            Json(b),
        )
            .into_response(),
        Err(c) => domain::error_response(
            c,
            "invoice creation rejected; verify customer, source order, lines and totals",
        ),
    }
}

async fn create_supplier_invoice(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<SupplierInvoiceInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "finance.supplier_invoices.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let curr = match currency(i.currency.as_deref()) {
        Some(v) => v,
        None => return domain::error_response(StatusCode::BAD_REQUEST, "invalid currency"),
    };
    let tax = i.tax_amount.as_deref().unwrap_or("0");
    if i.invoice_number.trim().is_empty()
        || i.invoice_number.trim().chars().count() > 48
        || i.lines.is_empty()
        || i.lines.len() > 500
        || !decimal(&i.subtotal, true)
        || !decimal(tax, false)
        || i.lines.iter().any(|line| {
            !decimal(&line.quantity, true)
                || !decimal(&line.unit_price, false)
                || line
                    .description
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 255)
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "invalid supplier invoice number, totals or lines",
        );
    }
    match create_invoice(InvoiceCreate {
        pool: &pool,
        principal: &p,
        tenant: p.tenant_id,
        permission: "finance.supplier_invoices.create",
        idempotency_key: idem,
        table: "supplier_invoices",
        party_column: "supplier_id",
        party: i.supplier_id,
        source_column: "purchase_order_id",
        source: i.purchase_order_id,
        number: &i.invoice_number,
        currency: curr,
        subtotal: &i.subtotal,
        tax,
        due: i.due_date.as_deref(),
        lines: &i.lines,
    })
    .await
    {
        Ok((s, b)) => (
            StatusCode::from_u16(s).unwrap_or(StatusCode::CREATED),
            Json(b),
        )
            .into_response(),
        Err(c) => domain::error_response(
            c,
            "supplier invoice creation rejected; verify supplier, purchase order, lines and totals",
        ),
    }
}

async fn create_customer_receipt(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ReceiptInput>,
) -> Response {
    create_payment(
        s,
        h,
        PaymentCreate {
            party: i.customer_id,
            number: &i.receipt_number,
            currency: i.currency.as_deref(),
            amount: &i.amount,
            date: &i.received_on,
            table: "customer_receipts",
            party_column: "customer_id",
            number_column: "receipt_number",
            date_column: "received_on",
            permission: "finance.customer_receipts.create",
        },
    )
    .await
}
async fn create_supplier_payment(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<SupplierPaymentInput>,
) -> Response {
    create_payment(
        s,
        h,
        PaymentCreate {
            party: i.supplier_id,
            number: &i.payment_number,
            currency: i.currency.as_deref(),
            amount: &i.amount,
            date: &i.paid_on,
            table: "supplier_payments",
            party_column: "supplier_id",
            number_column: "payment_number",
            date_column: "paid_on",
            permission: "finance.supplier_payments.create",
        },
    )
    .await
}
struct PaymentCreate<'a> {
    party: Uuid,
    number: &'a str,
    currency: Option<&'a str>,
    amount: &'a str,
    date: &'a str,
    table: &'static str,
    party_column: &'static str,
    number_column: &'static str,
    date_column: &'static str,
    permission: &'static str,
}

async fn create_payment(s: AppState, h: HeaderMap, input: PaymentCreate<'_>) -> Response {
    let PaymentCreate {
        party,
        number,
        currency: curr,
        amount,
        date,
        table,
        party_column: party_col,
        number_column: number_col,
        date_column: date_col,
        permission,
    } = input;
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, permission).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let curr = match currency(curr) {
        Some(v) => v,
        None => return domain::error_response(StatusCode::BAD_REQUEST, "invalid currency"),
    };
    if number.trim().is_empty() || number.trim().chars().count() > 48 || !decimal(amount, true) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "payment number and positive amount are required",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let principal = match domain::authorize_principal(&p, permission) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"party":party,"number":number,"currency":curr,"amount":amount,"date":date,"table":table});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let sql = format!(
        "INSERT INTO {table}(id,tenant_id,{party_col},{number_col},currency,amount,{date_col},created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,$8)"
    );
    let id = Uuid::new_v4();
    if sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .bind(p.tenant_id)
        .bind(party)
        .bind(number.trim())
        .bind(&curr)
        .bind(amount)
        .bind(date)
        .bind(principal.user_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "payment violates party, date, amount or unique-number constraints",
        );
    }
    let body =
        json!({"id":id,"number":number.trim(),"amount":amount,"currency":curr,"status":"DRAFT"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        principal.user_id,
        "payment.draft_created",
        table,
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, body.clone())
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
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn list_table(
    s: AppState,
    h: HeaderMap,
    permission: &'static str,
    sql: &'static str,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, permission).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, permission) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    match sqlx::query(sql).bind(p.tenant_id).fetch_all(&mut *tx).await {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    let cols = r.columns();
                    let mut v = serde_json::Map::new();
                    for col in cols {
                        let name = col.name();
                        if let Ok(x) = r.try_get::<String, _>(name) {
                            v.insert(name.to_owned(), json!(x));
                        } else if let Ok(x) = r.try_get::<Uuid, _>(name) {
                            v.insert(name.to_owned(), json!(x));
                        }
                    }
                    Value::Object(v)
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}
async fn list_sales_invoices(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_table(s,h,"sales.invoices.read","SELECT id,invoice_number,customer_id,currency,status,subtotal::text,tax_amount::text,total_amount::text FROM sales_invoices WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_supplier_invoices(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_table(s,h,"finance.supplier_invoices.read","SELECT id,invoice_number,supplier_id,currency,status,subtotal::text,tax_amount::text,total_amount::text FROM supplier_invoices WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_customer_receipts(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_table(s,h,"finance.customer_receipts.read","SELECT id,receipt_number,customer_id,currency,amount::text,status,received_on::text FROM customer_receipts WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_supplier_payments(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_table(s,h,"finance.supplier_payments.read","SELECT id,payment_number,supplier_id,currency,amount::text,status,paid_on::text FROM supplier_payments WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn financial_decimal_parser_rejects_negative_and_exponent_values() {
        assert!(decimal("100.0000", true));
        assert!(decimal("0.00", false));
        assert!(!decimal("0", true));
        assert!(!decimal("-1.00", false));
        assert!(!decimal("2e3", false));
        assert!(!decimal("1.00000", false));
    }
    #[test]
    fn sales_invoice_requires_a_confirmed_source_order() {
        assert!(invoice_source_state_valid("sales_invoices", "CONFIRMED"));
        assert!(!invoice_source_state_valid("sales_invoices", "DRAFT"));
        assert!(!invoice_source_state_valid("sales_invoices", "CANCELLED"));
    }

    #[test]
    fn supplier_invoice_requires_an_approved_or_receivable_source_order() {
        assert!(invoice_source_state_valid("supplier_invoices", "APPROVED"));
        assert!(invoice_source_state_valid(
            "supplier_invoices",
            "PARTIALLY_RECEIVED"
        ));
        assert!(invoice_source_state_valid("supplier_invoices", "RECEIVED"));
        assert!(!invoice_source_state_valid("supplier_invoices", "DRAFT"));
        assert!(!invoice_source_state_valid(
            "supplier_invoices",
            "CANCELLED"
        ));
    }
}

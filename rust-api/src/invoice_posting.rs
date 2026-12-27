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

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Debug, Deserialize)]
struct InvoicePostingInput {
    period_id: Uuid,
    effective_date: String,
    debit_account_id: Uuid,
    credit_account_id: Uuid,
    tax_account_id: Option<Uuid>,
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| (8..=200).contains(&v.len()))
        .ok_or(StatusCode::BAD_REQUEST)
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
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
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
    let idem = match idempotency_key(&headers) {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "valid Idempotency-Key required"),
    };
    if input.effective_date.len() != 10 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "effective_date must use YYYY-MM-DD",
        );
    }

    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(tx) => tx,
        Err(status) => return domain::error_response(status, "database unavailable"),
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
    let claim = match domain::claim_idempotency(&mut tx, principal.tenant_id, idem, &request).await
    {
        Ok(v) => v,
        Err(status) => return domain::error_response(status, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idempotency_id) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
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
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

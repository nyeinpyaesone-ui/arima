//! Customer credit-limit enforcement and exposure views.
//!
//! A positive `customers.credit_limit` enables credit control. A zero limit
//! disables it so existing tenants with the schema default keep working.
//! Exposure combines open customer receivables (DRAFT/POSTED sales invoices net
//! of POSTED receipt allocations) with the remaining value of confirmed sales
//! orders that have not yet been invoiced.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{AppState, domain};

pub(crate) struct CreditPosition {
    pub(crate) credit_limit: String,
    pub(crate) currency: String,
    pub(crate) enforced: bool,
    pub(crate) open_receivables: String,
    pub(crate) open_invoice_count: i64,
    pub(crate) order_commitments: String,
    pub(crate) open_order_count: i64,
    pub(crate) exposure: String,
    pub(crate) available_credit: Option<String>,
    pub(crate) over_limit: bool,
    pub(crate) foreign_currency_documents: i64,
}

fn error(status: StatusCode, detail: &'static str) -> Response {
    crate::contract::error_response(status, detail)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/finance/customers/{customer_id}/credit-exposure",
        get(credit_exposure),
    )
}

/// Lock the customer row before computing exposure for a write-side credit decision.
 ///
 /// The separate statement after acquiring the lock observes commitments
 /// committed before the lock.
async fn position_impl(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    customer_id: Uuid,
    lock_customer: bool,
) -> Result<Option<CreditPosition>, StatusCode> {
    position_impl(tx, tenant, customer_id, true).await
}

/// Compute a credit position for a read-only request without taking a row lock.
pub(crate) async fn position_read_only(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    customer_id: Uuid,
) -> Result<Option<CreditPosition>, StatusCode> {
    position_impl(tx, tenant, customer_id, false).await
}


///
/// The customer lock serializes order confirmation and direct invoice creation
/// per customer. The exposure query runs as a separate statement after the
/// lock is acquired so it observes commitments committed before the lock.
pub(crate) async fn position_for_update(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    customer_id: Uuid,
) -> Result<Option<CreditPosition>, StatusCode> {
    let customer_sql = if lock_customer {
        "SELECT credit_limit::text AS credit_limit, currency, (credit_limit > 0) AS enforced
         FROM customers WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    } else {
        "SELECT credit_limit::text AS credit_limit, currency, (credit_limit > 0) AS enforced
         FROM customers WHERE tenant_id=$1 AND id=$2"
    };
    let customer = sqlx::query(customer_sql)
    .bind(tenant)
    .bind(customer_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let Some(customer) = customer else {
        return Ok(None);
    };
    let credit_limit: String = customer.get("credit_limit");
    let currency: String = customer.get("currency");
    let enforced: bool = customer.get("enforced");

    let row = sqlx::query(
        "SELECT
            COALESCE(ar.outstanding, 0)::numeric(20,4)::text AS open_receivables,
            COALESCE(ar.invoice_count, 0)::bigint AS open_invoice_count,
            COALESCE(oc.committed, 0)::numeric(20,4)::text AS order_commitments,
            COALESCE(oc.order_count, 0)::bigint AS open_order_count,
            fx_docs.documents::bigint AS foreign_currency_documents,
            (COALESCE(ar.outstanding, 0) + COALESCE(oc.committed, 0))::numeric(20,4)::text AS exposure,
            GREATEST($3::numeric - (COALESCE(ar.outstanding, 0) + COALESCE(oc.committed, 0)), 0)::numeric(20,4)::text AS available_credit,
            (COALESCE(ar.outstanding, 0) + COALESCE(oc.committed, 0)) > $3::numeric AS over_limit
         FROM (SELECT $1::uuid AS tenant_id, $2::uuid AS customer_id) AS scope
         LEFT JOIN LATERAL (
             SELECT SUM(i.total_amount - COALESCE(alloc.amount, 0)) AS outstanding,
                    COUNT(*) AS invoice_count
             FROM sales_invoices i
             LEFT JOIN LATERAL (
                 SELECT SUM(a.amount) AS amount
                 FROM customer_receipt_allocations a
                 JOIN customer_receipts r ON r.tenant_id=a.tenant_id AND r.id=a.receipt_id
                 WHERE a.tenant_id=i.tenant_id AND a.invoice_id=i.id AND r.status='POSTED'
             ) alloc ON TRUE
             WHERE i.tenant_id=scope.tenant_id AND i.customer_id=scope.customer_id
               AND i.status IN ('DRAFT','POSTED') AND i.currency=$4
         ) ar ON TRUE
         LEFT JOIN LATERAL (
             SELECT SUM(GREATEST(order_lines.total - COALESCE(inv.invoiced, 0), 0)) AS committed,
                    COUNT(*) AS order_count
             FROM sales_orders o
             LEFT JOIN LATERAL (
                 SELECT SUM(ROUND(l.quantity * l.unit_price - l.discount_amount, 4)) AS total
                 FROM sales_order_lines l
                 WHERE l.tenant_id=o.tenant_id AND l.sales_order_id=o.id
             ) order_lines ON TRUE
             LEFT JOIN LATERAL (
                 SELECT SUM(i.total_amount) AS invoiced
                 FROM sales_invoices i
                 WHERE i.tenant_id=o.tenant_id AND i.sales_order_id=o.id
                   AND i.status <> 'VOID' AND i.currency=o.currency
             ) inv ON TRUE
             WHERE o.tenant_id=scope.tenant_id AND o.customer_id=scope.customer_id
               AND o.status='CONFIRMED' AND o.currency=$4
         ) oc ON TRUE
         LEFT JOIN LATERAL (
             SELECT
                 (SELECT COUNT(*) FROM sales_invoices i
                  WHERE i.tenant_id=scope.tenant_id AND i.customer_id=scope.customer_id
                    AND i.status IN ('DRAFT','POSTED') AND i.currency<>$4)
                 +
                 (SELECT COUNT(*) FROM sales_orders o
                  WHERE o.tenant_id=scope.tenant_id AND o.customer_id=scope.customer_id
                    AND o.status='CONFIRMED' AND o.currency<>$4) AS documents
         ) fx_docs ON TRUE",
    )
    .bind(tenant)
    .bind(customer_id)
    .bind(&credit_limit)
    .bind(&currency)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let exposure: String = row.get("exposure");
    let available_credit: String = row.get("available_credit");
    Ok(Some(CreditPosition {
        credit_limit,
        currency: currency.clone(),
        enforced,
        open_receivables: row.get("open_receivables"),
        open_invoice_count: row.get("open_invoice_count"),
        order_commitments: row.get("order_commitments"),
        open_order_count: row.get("open_order_count"),
        exposure,
        available_credit: if enforced {
            Some(available_credit)
        } else {
            None
        },
        over_limit: row.get("over_limit"),
        foreign_currency_documents: row.get("foreign_currency_documents"),
    }))
}

/// Ensure a new commitment on `customer_id` keeps exposure within the limit.
///
/// Returns `CONFLICT` when the limit would be exceeded, `UNPROCESSABLE_ENTITY`
/// when exposure cannot be evaluated in the document currency, and `NOT_FOUND`
/// when the customer is missing from the tenant.
pub(crate) async fn ensure_credit_available(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    customer_id: Uuid,
    amount: &str,
    currency: &str,
) -> Result<(), StatusCode> {
    let position = position_for_update(tx, tenant, customer_id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    if !position.enforced {
        return Ok(());
    }
    if position.currency != currency || position.foreign_currency_documents > 0 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let within_limit =
        sqlx::query_scalar::<_, bool>("SELECT $1::numeric + $2::numeric <= $3::numeric")
            .bind(&position.exposure)
            .bind(amount)
            .bind(&position.credit_limit)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if within_limit {
        Ok(())
    } else {
        Err(StatusCode::CONFLICT)
    }
}

async fn credit_exposure(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(customer_id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "finance.receivables.read").await {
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
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    let p = match domain::authorize_in_transaction(&headers, &mut tx, "finance.receivables.read")
        .await
    {
        Ok(value) => value,
        Err(status) => return error(status, "authorization failed"),
    };
    let position = match position_read_only(&mut tx, p.tenant_id, customer_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return error(StatusCode::NOT_FOUND, "customer not found in this tenant"),
        Err(status) => return error(status, "database unavailable"),
    };
    let body = json!({
        "customer_id": customer_id,
        "credit_limit": position.credit_limit,
        "currency": position.currency,
        "credit_enforced": position.enforced,
        "open_receivables": position.open_receivables,
        "open_invoice_count": position.open_invoice_count,
        "order_commitments": position.order_commitments,
        "open_order_count": position.open_order_count,
        "exposure": position.exposure,
        "available_credit": position.available_credit,
        "over_limit": position.over_limit,
        "foreign_currency_documents": position.foreign_currency_documents,
    });
    if tx.rollback().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{Router, http::Method};
    use serde_json::{Value, json};
    use sqlx::PgPool;

    #[tokio::test]
    async fn credit_limit_blocks_new_commitments_until_posted_receipt_clears_exposure() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "credit-control",
            &[
                "crm.customers.read",
                "crm.customers.create",
                "sales.orders.read",
                "sales.orders.create",
                "sales.orders.confirm",
                "sales.invoices.read",
                "sales.invoices.create",
                "finance.receivables.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Credit widget','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-CR-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");

        let app = Router::new()
            .merge(routes())
            .merge(crate::commerce::routes())
            .merge(crate::finance_ops::routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        let (status, customer) = send_json(
            &app,
            Method::POST,
            "/crm/customers",
            &token,
            Some("credit-customer-001"),
            Some(json!({
                "code": format!("C-{tenant}"),
                "name": "Credit customer",
                "credit_limit": "100.0000",
                "currency": "MMK"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let customer_id = customer["id"].as_str().expect("customer id").to_owned();

        let (order_status, order) = send_json(
            &app,
            Method::POST,
            "/sales/orders",
            &token,
            Some("credit-order-001"),
            Some(json!({
                "customer_id": customer_id,
                "order_number": format!("SO-CR-1-{tenant}"),
                "lines": [{"item_id": item, "quantity": "2", "unit_price": "40"}]
            })),
        )
        .await;
        assert_eq!(order_status, StatusCode::CREATED);
        let order_id = order["id"].as_str().expect("order id").to_owned();
        let (confirm_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/sales/orders/{order_id}/confirm"),
            &token,
            Some("credit-confirm-001"),
            None,
        )
        .await;
        assert_eq!(confirm_status, StatusCode::OK);

        let exposure_uri = format!("/finance/customers/{customer_id}/credit-exposure");
        let (exposure_status, exposure) =
            send_json(&app, Method::GET, &exposure_uri, &token, None, None).await;
        assert_eq!(exposure_status, StatusCode::OK);
        assert_eq!(exposure["credit_enforced"], true);
        assert_eq!(exposure["exposure"], "80.0000");
        assert_eq!(exposure["order_commitments"], "80.0000");
        assert_eq!(exposure["available_credit"], "20.0000");
        assert_eq!(exposure["over_limit"], false);

        // A second confirmation would push exposure to 110 > 100.
        let (second_status, second_order) = send_json(
            &app,
            Method::POST,
            "/sales/orders",
            &token,
            Some("credit-order-002"),
            Some(json!({
                "customer_id": customer_id,
                "order_number": format!("SO-CR-2-{tenant}"),
                "lines": [{"item_id": item, "quantity": "1", "unit_price": "30"}]
            })),
        )
        .await;
        assert_eq!(second_status, StatusCode::CREATED);
        let second_id = second_order["id"].as_str().expect("second order id");
        let (rejected_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/sales/orders/{second_id}/confirm"),
            &token,
            Some("credit-confirm-002"),
            None,
        )
        .await;
        assert_eq!(rejected_status, StatusCode::CONFLICT);
        let second_state: String = sqlx::query_scalar(
            "SELECT status FROM sales_orders WHERE tenant_id=$1 AND id=$2::uuid",
        )
        .bind(tenant)
        .bind(second_id)
        .fetch_one(&admin)
        .await
        .expect("read rejected order status");
        assert_eq!(second_state, "DRAFT");

        // A direct (unlinked) invoice is also a new commitment: 80 + 25 > 100.
        let (direct_status, _) = send_json(
            &app,
            Method::POST,
            "/sales/invoices",
            &token,
            Some("credit-invoice-direct-001"),
            Some(json!({
                "customer_id": customer_id,
                "invoice_number": format!("SI-CR-D-{tenant}"),
                "subtotal": "25",
                "lines": [{"item_id": item, "quantity": "1", "unit_price": "25"}]
            })),
        )
        .await;
        assert_eq!(direct_status, StatusCode::CONFLICT);

        // Invoicing the confirmed order transfers its commitment into AR
        // without double-counting it.
        let (invoice_status, invoice) = send_json(
            &app,
            Method::POST,
            "/sales/invoices",
            &token,
            Some("credit-invoice-order-001"),
            Some(json!({
                "customer_id": customer_id,
                "sales_order_id": order_id,
                "invoice_number": format!("SI-CR-O-{tenant}"),
                "subtotal": "80",
                "lines": [{"item_id": item, "quantity": "2", "unit_price": "40"}]
            })),
        )
        .await;
        assert_eq!(invoice_status, StatusCode::CREATED);
        let invoice_id = invoice["id"].as_str().expect("invoice id").to_owned();
        let (after_invoice_status, after_invoice) =
            send_json(&app, Method::GET, &exposure_uri, &token, None, None).await;
        assert_eq!(after_invoice_status, StatusCode::OK);
        assert_eq!(after_invoice["exposure"], "80.0000");
        assert_eq!(after_invoice["open_receivables"], "80.0000");
        assert_eq!(after_invoice["order_commitments"], "0.0000");
        assert_eq!(after_invoice["open_invoice_count"], 1);

        // Seed a posted receipt allocation against the invoice; exposure drops
        // to zero and the direct invoice is accepted.
        seed_posted_receipt(&admin, tenant, user, &customer_id, &invoice_id, "80").await;
        let (cleared_status, cleared) =
            send_json(&app, Method::GET, &exposure_uri, &token, None, None).await;
        assert_eq!(cleared_status, StatusCode::OK);
        assert_eq!(cleared["exposure"], "0.0000");
        assert_eq!(cleared["available_credit"], "100.0000");

        let (accepted_status, _) = send_json(
            &app,
            Method::POST,
            "/sales/invoices",
            &token,
            Some("credit-invoice-direct-002"),
            Some(json!({
                "customer_id": customer_id,
                "invoice_number": format!("SI-CR-D2-{tenant}"),
                "subtotal": "25",
                "lines": [{"item_id": item, "quantity": "1", "unit_price": "25"}]
            })),
        )
        .await;
        assert_eq!(accepted_status, StatusCode::CREATED);

        // Currency mismatch cannot be evaluated against an MMK limit.
        let (usd_order_status, usd_order) = send_json(
            &app,
            Method::POST,
            "/sales/orders",
            &token,
            Some("credit-order-usd"),
            Some(json!({
                "customer_id": customer_id,
                "order_number": format!("SO-CR-USD-{tenant}"),
                "currency": "USD",
                "lines": [{"item_id": item, "quantity": "1", "unit_price": "10"}]
            })),
        )
        .await;
        assert_eq!(usd_order_status, StatusCode::CREATED);
        let usd_order_id = usd_order["id"].as_str().expect("usd order id");
        let (usd_confirm_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/sales/orders/{usd_order_id}/confirm"),
            &token,
            Some("credit-confirm-usd"),
            None,
        )
        .await;
        assert_eq!(usd_confirm_status, StatusCode::UNPROCESSABLE_ENTITY);

        // A customer with the default zero limit keeps unlimited credit.
        let (unlimited_status, unlimited) = send_json(
            &app,
            Method::POST,
            "/crm/customers",
            &token,
            Some("credit-customer-unlimited"),
            Some(json!({
                "code": format!("CU-{tenant}"),
                "name": "Unlimited customer"
            })),
        )
        .await;
        assert_eq!(unlimited_status, StatusCode::CREATED);
        let unlimited_id = unlimited["id"].as_str().expect("unlimited customer id");
        let (unlimited_exposure_status, unlimited_exposure) = send_json(
            &app,
            Method::GET,
            &format!("/finance/customers/{unlimited_id}/credit-exposure"),
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(unlimited_exposure_status, StatusCode::OK);
        assert_eq!(unlimited_exposure["credit_enforced"], false);
        assert_eq!(unlimited_exposure["available_credit"], Value::Null);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn credit_exposure_read_does_not_lock_customer_row() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "credit-read-lock",
            &[
                "crm.customers.read",
                "crm.customers.create",
                "finance.receivables.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let token = identity.token.clone();
        let app = Router::new()
            .merge(routes())
            .merge(crate::commerce::routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        let (create_status, customer) = send_json(
            &app,
            Method::POST,
            "/crm/customers",
            &token,
            Some("credit-read-lock-customer"),
            Some(json!({
                "code": format!("CRL-{tenant}"),
                "name": "Credit read lock customer",
                "credit_limit": "100.0000",
                "currency": "MMK"
            })),
        )
        .await;
        assert_eq!(create_status, StatusCode::CREATED);
        let customer_id = customer["id"].as_str().expect("customer id").to_owned();

        // Hold the customer's row lock on the admin connection. The GET path
        // must remain a plain read and complete without waiting for this lock.
        let mut held_lock = admin.begin().await.expect("begin customer lock");
        sqlx::query(
            "SELECT id FROM customers WHERE tenant_id=$1 AND id=$2::uuid FOR UPDATE",
        )
        .bind(tenant)
        .bind(&customer_id)
        .fetch_one(&mut *held_lock)
        .await
        .expect("lock customer row");

        let uri = format!("/finance/customers/{customer_id}/credit-exposure");
        let (status, _) = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            send_json(&app, Method::GET, &uri, &token, None, None),
        )
        .await
        .expect("credit exposure GET must not wait on a customer row lock");
        assert_eq!(status, StatusCode::OK);

        held_lock.rollback().await.expect("release customer lock");
        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn credit_exposure_requires_permission_and_is_tenant_scoped() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let denied = seed_identity(&admin, "credit-denied", &["sales.orders.read"]).await;
        let customer = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO customers(id,tenant_id,code,name,credit_limit)
             VALUES($1,$2,$3,'Scoped customer',100)",
        )
        .bind(customer)
        .bind(denied.tenant)
        .bind(format!("CS-{}", customer.simple()))
        .execute(&admin)
        .await
        .expect("seed tenant customer");

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let uri = format!("/finance/customers/{customer}/credit-exposure");
        let (forbidden_status, _) =
            send_json(&app, Method::GET, &uri, &denied.token, None, None).await;
        assert_eq!(forbidden_status, StatusCode::FORBIDDEN);

        let foreign = seed_identity(&admin, "credit-foreign", &["finance.receivables.read"]).await;
        let (hidden_status, _) =
            send_json(&app, Method::GET, &uri, &foreign.token, None, None).await;
        assert_eq!(
            hidden_status,
            StatusCode::NOT_FOUND,
            "another tenant must not observe this customer's credit exposure"
        );
        denied.finish().await;
        foreign.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    async fn seed_posted_receipt(
        admin: &PgPool,
        tenant: Uuid,
        user: Uuid,
        customer: &str,
        invoice: &str,
        amount: &str,
    ) {
        let period = Uuid::new_v4();
        let debit_account = Uuid::new_v4();
        let credit_account = Uuid::new_v4();
        let journal = Uuid::new_v4();
        let receipt = Uuid::new_v4();
        let mut tx = admin.begin().await.expect("begin receipt fixture");
        sqlx::query(
            "INSERT INTO accounting_periods(id,tenant_id,name,starts_on,ends_on)
             VALUES($1,$2,$3,date_trunc('month',CURRENT_DATE)::date,(date_trunc('month',CURRENT_DATE)+interval '1 month - 1 day')::date)",
        )
        .bind(period)
        .bind(tenant)
        .bind(format!("Credit fixture {period}"))
        .execute(&mut *tx)
        .await
        .expect("seed accounting period");
        for (account, code, name, account_type, normal_balance) in [
            (debit_account, "1000", "Cash", "ASSET", "DEBIT"),
            (credit_account, "1100", "Receivables", "ASSET", "DEBIT"),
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
            .execute(&mut *tx)
            .await
            .expect("seed ledger account");
        }
        sqlx::query(
            "INSERT INTO journal_entries(id,tenant_id,period_id,created_by,journal_number,effective_date,description,currency)
             VALUES($1,$2,$3,$4,$5,CURRENT_DATE,'Credit fixture receipt','MMK')",
        )
        .bind(journal)
        .bind(tenant)
        .bind(period)
        .bind(user)
        .bind(format!("J{}", journal.simple()))
        .execute(&mut *tx)
        .await
        .expect("seed draft journal");
        for (line, account, debit, credit) in [
            (1, debit_account, amount, "0"),
            (2, credit_account, "0", amount),
        ] {
            sqlx::query(
                "INSERT INTO journal_lines(id,tenant_id,journal_id,account_id,line_number,debit,credit)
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
            .expect("seed journal line");
        }
        sqlx::query(
            "UPDATE journal_entries SET status='POSTED', posted_at=now() WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(journal)
        .execute(&mut *tx)
        .await
        .expect("post fixture journal");
        sqlx::query(
            "INSERT INTO customer_receipts(id,tenant_id,customer_id,receipt_number,currency,amount,received_on,created_by)
             VALUES($1,$2,$3::uuid,$4,'MMK',$5::numeric,CURRENT_DATE,$6)",
        )
        .bind(receipt)
        .bind(tenant)
        .bind(customer)
        .bind(format!("R-CR-{receipt}"))
        .bind(amount)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("seed draft customer receipt");
        sqlx::query(
            "INSERT INTO customer_receipt_allocations(id,tenant_id,receipt_id,invoice_id,amount)
             VALUES($1,$2,$3::uuid,$4::uuid,$5::numeric)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(receipt)
        .bind(invoice)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .expect("seed receipt allocation");
        sqlx::query(
            "UPDATE customer_receipts SET status='POSTED', posted_journal_id=$3
             WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(receipt)
        .bind(journal)
        .execute(&mut *tx)
        .await
        .expect("post fixture receipt");
        tx.commit().await.expect("commit receipt fixture");
    }
}

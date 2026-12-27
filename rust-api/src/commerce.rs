use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

#[derive(Debug, Deserialize, Serialize)]
struct CustomerInput {
    code: String,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    tax_identifier: Option<String>,
    credit_limit: Option<String>,
    currency: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SalesOrderLineInput {
    item_id: Uuid,
    description: Option<String>,
    quantity: String,
    unit_price: String,
    discount_amount: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SalesOrderInput {
    customer_id: Uuid,
    order_number: String,
    currency: Option<String>,
    notes: Option<String>,
    lines: Vec<SalesOrderLineInput>,
}

fn decimal(value: &str, positive: bool) -> bool {
    if value.is_empty() || value.starts_with('-') || value.starts_with('+') {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || whole.len() > 16
    {
        return false;
    }
    if fraction
        .is_some_and(|v| v.is_empty() || v.len() > 4 || !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    if positive {
        whole.bytes().any(|b| b != b'0') || fraction.is_some_and(|v| v.bytes().any(|b| b != b'0'))
    } else {
        true
    }
}

fn key(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/crm/customers", get(list_customers).post(create_customer))
        .route(
            "/sales/orders",
            get(list_sales_orders).post(create_sales_order),
        )
        .route(
            "/sales/orders/{id}/confirm",
            axum::routing::post(confirm_sales_order),
        )
}

async fn list_customers(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "crm.customers.read").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "crm.customers.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows = sqlx::query("SELECT id,code,name,email,phone,tax_identifier,credit_limit::text,currency,is_active FROM customers WHERE tenant_id=$1 ORDER BY code LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({
            "id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),
            "name":r.get::<String,_>("name"),"email":r.get::<Option<String>,_>("email"),
            "phone":r.get::<Option<String>,_>("phone"),"tax_identifier":r.get::<Option<String>,_>("tax_identifier"),
            "credit_limit":r.get::<String,_>("credit_limit"),"currency":r.get::<String,_>("currency"),
            "is_active":r.get::<bool,_>("is_active")
        })).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}

async fn create_customer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CustomerInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "crm.customers.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.code.trim().is_empty()
        || input.code.len() > 40
        || input.name.trim().is_empty()
        || input.name.len() > 180
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "customer code and name are required and must fit their limits",
        );
    }
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "crm.customers.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO customers(id,tenant_id,code,name,email,phone,tax_identifier,credit_limit,currency) VALUES($1,$2,$3,$4,$5,$6,$7,$8::numeric,$9)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim())
        .bind(input.email.as_deref()).bind(input.phone.as_deref()).bind(input.tax_identifier.as_deref())
        .bind(input.credit_limit.as_deref().unwrap_or("0")).bind(&currency).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "customer code or credit limit violates tenant constraints",
        );
    }
    let body = json!({"id":id,"code":input.code.trim(),"name":input.name.trim(),"currency":currency,"is_active":true});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "customer.created",
        "customer",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

async fn list_sales_orders(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "sales.orders.read").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "sales.orders.read") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let rows=sqlx::query("SELECT o.id,o.order_number,o.customer_id,c.name AS customer_name,o.currency,o.status,o.notes,o.created_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',l.id,'line_number',l.line_number,'item_id',l.item_id,'description',l.description,'quantity',l.quantity::text,'quantity_shipped',COALESCE(shipped.quantity_shipped,0)::text,'quantity_remaining',(l.quantity-COALESCE(shipped.quantity_shipped,0))::text,'unit_price',l.unit_price::text,'discount_amount',l.discount_amount::text) ORDER BY l.line_number) FROM sales_order_lines l LEFT JOIN LATERAL (SELECT SUM(sl.quantity) AS quantity_shipped FROM sales_shipment_lines sl JOIN sales_shipments sh ON sh.tenant_id=sl.tenant_id AND sh.id=sl.shipment_id WHERE sl.tenant_id=l.tenant_id AND sl.sales_order_line_id=l.id AND sh.status='POSTED') shipped ON true WHERE l.tenant_id=o.tenant_id AND l.sales_order_id=o.id),'[]'::jsonb) AS lines FROM sales_orders o JOIN customers c ON c.tenant_id=o.tenant_id AND c.id=o.customer_id WHERE o.tenant_id=$1 ORDER BY o.created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({
            "id":r.get::<Uuid,_>("id"),"order_number":r.get::<String,_>("order_number"),
            "customer_id":r.get::<Uuid,_>("customer_id"),"customer_name":r.get::<String,_>("customer_name"),
            "currency":r.get::<String,_>("currency"),"status":r.get::<String,_>("status"),
            "notes":r.get::<String,_>("notes"),"created_at":r.get::<String,_>("created_at"),
            "lines":r.get::<Value,_>("lines")
        })).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable"),
    }
}

async fn create_sales_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<SalesOrderInput>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "sales.orders.create").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    if input.order_number.trim().is_empty()
        || input.order_number.len() > 48
        || input.lines.is_empty()
        || input.lines.len() > 500
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "order number and 1..=500 order lines are required",
        );
    }
    let currency = input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "currency must be a three-letter code",
        );
    }
    for line in &input.lines {
        if !decimal(&line.quantity, true)
            || !decimal(&line.unit_price, false)
            || !decimal(line.discount_amount.as_deref().unwrap_or("0"), false)
        {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "line quantities and prices must be valid non-negative decimals; quantity must be positive",
            );
        }
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "sales.orders.create") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (
            StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
            Json(body),
        )
            .into_response();
    }
    let IdempotencyResult::New(idem_id) = claim else {
        return domain::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "idempotency outcome unavailable",
        );
    };
    let customer = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM customers WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(input.customer_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(customer, Ok(Some(true))) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "active customer not found in this tenant",
        );
    }
    let order_id = Uuid::new_v4();
    let inserted=sqlx::query("INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,notes,created_by) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(order_id).bind(p.tenant_id).bind(input.customer_id).bind(input.order_number.trim())
        .bind(&currency).bind(input.notes.as_deref().unwrap_or("")).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "sales order number or header violates tenant constraints",
        );
    }
    for (index, line) in input.lines.iter().enumerate() {
        let active = sqlx::query_scalar::<_, bool>(
            "SELECT is_active FROM inventory_items WHERE tenant_id=$1 AND id=$2",
        )
        .bind(p.tenant_id)
        .bind(line.item_id)
        .fetch_optional(&mut *tx)
        .await;
        if !matches!(active, Ok(Some(true))) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "order line references an inactive or unknown item",
            );
        }
        let inserted=sqlx::query("INSERT INTO sales_order_lines(id,tenant_id,sales_order_id,line_number,item_id,description,quantity,unit_price,discount_amount) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(order_id).bind((index+1) as i32).bind(line.item_id)
            .bind(line.description.as_deref().unwrap_or("")).bind(&line.quantity).bind(&line.unit_price)
            .bind(line.discount_amount.as_deref().unwrap_or("0")).execute(&mut *tx).await;
        if inserted.is_err() {
            return domain::error_response(
                StatusCode::BAD_REQUEST,
                "order line violates item or amount constraints",
            );
        }
    }
    let body = json!({"id":order_id,"order_number":input.order_number.trim(),"customer_id":input.customer_id,"currency":currency,"status":"DRAFT","line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "sales_order.created",
        "sales_order",
        order_id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, idem_id, 201, body.clone())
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

async fn confirm_sales_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(pool) = state.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let principal = match domain::authorize(&headers, &pool, "sales.orders.confirm").await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let idem = match key(&headers) {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "valid Idempotency-Key required"),
    };
    let request = json!({"action":"confirm_sales_order","id":id});
    let mut tx = match domain::begin_tenant(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "database unavailable"),
    };
    let p = match domain::authorize_principal(&principal, "sales.orders.confirm") {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v,
        Err(s) => return domain::error_response(s, "idempotency conflict"),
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
    let row =
        sqlx::query("SELECT status, customer_id, currency FROM sales_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(p.tenant_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await;
    let Ok(Some(row)) = row else {
        return domain::error_response(StatusCode::NOT_FOUND, "sales order not found");
    };
    if row.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only draft sales orders can be confirmed",
        );
    }
    let line_stats = sqlx::query(
        "SELECT COUNT(*)::bigint AS line_count, \
         COALESCE(SUM(ROUND(quantity * unit_price - discount_amount, 4)), 0)::text AS order_total \
         FROM sales_order_lines WHERE tenant_id=$1 AND sales_order_id=$2",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await;
    let Ok(line_stats) = line_stats else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    if line_stats.get::<i64, _>("line_count") == 0 {
        return domain::error_response(
            StatusCode::CONFLICT,
            "sales order must contain at least one line",
        );
    }
    let order_total: String = line_stats.get("order_total");
    let customer_id: Uuid = row.get("customer_id");
    let currency: String = row.get("currency");
    let credit_result = crate::credit::ensure_credit_available(
        &mut tx,
        p.tenant_id,
        customer_id,
        &order_total,
        &currency,
    )
    .await;
    if let Err(status) = credit_result {
        return match status {
            StatusCode::CONFLICT => {
                domain::error_response(StatusCode::CONFLICT, "customer credit limit exceeded")
            }
            StatusCode::UNPROCESSABLE_ENTITY => domain::error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "customer credit exposure cannot be evaluated in this currency",
            ),
            StatusCode::NOT_FOUND => {
                domain::error_response(StatusCode::CONFLICT, "customer not found in this tenant")
            }
            _ => domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "credit limit check unavailable",
            ),
        };
    }
    if sqlx::query("UPDATE sales_orders SET status='CONFIRMED' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "sales order confirmation failed",
        );
    }
    let body = json!({"id":id,"status":"CONFIRMED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "sales_order.confirmed",
        "sales_order",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, body.clone())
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
    use super::*;
    #[test]
    fn decimal_parser_rejects_float_and_excess_precision() {
        assert!(decimal("12.3400", true));
        assert!(decimal("0.00", false));
        assert!(!decimal("0", true));
        assert!(!decimal("-1", false));
        assert!(!decimal("1.00000", false));
        assert!(!decimal("1e3", false));
    }
}

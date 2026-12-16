use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Column, PgPool, Row};
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
struct ShipmentLine {
    sales_order_line_id: Uuid,
    quantity: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct ShipmentInput {
    sales_order_id: Uuid,
    warehouse_id: Uuid,
    shipment_number: String,
    lines: Vec<ShipmentLine>,
}
#[derive(Debug, Deserialize, Serialize)]
struct ReturnLine {
    source_line_id: Uuid,
    quantity: String,
}
#[derive(Debug, Deserialize, Serialize)]
struct ReturnInput {
    source_id: Uuid,
    return_number: String,
    reason: String,
    lines: Vec<ReturnLine>,
}
fn error(s: StatusCode, d: &'static str) -> Response {
    crate::contract::error_response(s, d)
}
fn key(h: &HeaderMap) -> Result<&str, StatusCode> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=200).contains(&v.trim().len()))
        .ok_or(StatusCode::BAD_REQUEST)
}
fn qty(v: &str) -> bool {
    if v.is_empty() || v.starts_with('-') || v.starts_with('+') {
        return false;
    }
    let mut p = v.split('.');
    let w = p.next().unwrap_or_default();
    let f = p.next();
    p.next().is_none()
        && !w.is_empty()
        && w.len() <= 16
        && w.bytes().all(|b| b.is_ascii_digit())
        && f.is_none_or(|x| !x.is_empty() && x.len() <= 4 && x.bytes().all(|b| b.is_ascii_digit()))
        && (w.bytes().any(|b| b != b'0') || f.is_some_and(|x| x.bytes().any(|b| b != b'0')))
}
async fn begin(
    pool: &PgPool,
    t: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, StatusCode> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, t)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(tx)
}
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/fulfillment/shipments",
            get(list_shipments).post(create_shipment),
        )
        .route(
            "/fulfillment/shipments/{id}/post",
            axum::routing::post(post_shipment),
        )
        .route(
            "/sales/returns",
            get(list_sales_returns).post(create_sales_return),
        )
        .route(
            "/sales/returns/{id}/post",
            axum::routing::post(post_sales_return),
        )
        .route(
            "/procurement/returns",
            get(list_purchase_returns).post(create_purchase_return),
        )
        .route(
            "/procurement/returns/{id}/post",
            axum::routing::post(post_purchase_return),
        )
}
async fn list_shipments(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.read").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "fulfillment.shipments.read").await
    {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT ss.id,ss.sales_order_id,ss.warehouse_id,ss.shipment_number,ss.status,ss.created_at::text,ss.posted_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',sl.id,'item_id',sl.item_id,'quantity',sl.quantity::text) ORDER BY sl.id) FROM sales_shipment_lines sl WHERE sl.tenant_id=ss.tenant_id AND sl.shipment_id=ss.id),'[]'::jsonb) AS lines FROM sales_shipments ss WHERE ss.tenant_id=$1 ORDER BY ss.created_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"sales_order_id":r.get::<Uuid,_>("sales_order_id"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"shipment_number":r.get::<String,_>("shipment_number"),"status":r.get::<String,_>("status"),"created_at":r.get::<String,_>("created_at"),"posted_at":r.get::<Option<String>,_>("posted_at"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_shipment(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ShipmentInput>,
) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.create").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required"),
    };
    if i.shipment_number.trim().is_empty()
        || i.lines.is_empty()
        || i.lines.len() > 500
        || i.lines.iter().any(|l| !qty(&l.quantity))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "shipment number and 1..=500 positive quantity lines are required",
        );
    }
    let req = match serde_json::to_value(&i) {
        Ok(v) => v,
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p =
        match domain::authorize_in_transaction(&h, &mut tx, "fulfillment.shipments.create").await {
            Ok(v) => v,
            Err(c) => return error(c, "authorization failed"),
        };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let order =
        sqlx::query("SELECT status FROM sales_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(p.tenant_id)
            .bind(i.sales_order_id)
            .fetch_optional(&mut *tx)
            .await;
    if !matches!(order,Ok(Some(ref r)) if r.get::<String,_>("status")=="CONFIRMED") {
        return error(
            StatusCode::CONFLICT,
            "sales order must be confirmed before shipment",
        );
    }
    let wh = sqlx::query_scalar::<_, bool>(
        "SELECT is_active FROM warehouses WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(i.warehouse_id)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(wh, Ok(Some(true))) {
        return error(StatusCode::CONFLICT, "active warehouse not found");
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO sales_shipments(id,tenant_id,sales_order_id,warehouse_id,shipment_number,created_by) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(p.tenant_id).bind(i.sales_order_id).bind(i.warehouse_id).bind(i.shipment_number.trim()).bind(p.user_id).execute(&mut *tx).await.is_err(){return error(StatusCode::CONFLICT,"shipment number or header violates tenant constraints");}
    for line in &i.lines {
        let source=sqlx::query("SELECT item_id FROM sales_order_lines WHERE tenant_id=$1 AND sales_order_id=$2 AND id=$3").bind(p.tenant_id).bind(i.sales_order_id).bind(line.sales_order_line_id).fetch_optional(&mut *tx).await;
        let Ok(Some(source)) = source else {
            return error(
                StatusCode::CONFLICT,
                "shipment line does not belong to the selected sales order",
            );
        };
        if sqlx::query("INSERT INTO sales_shipment_lines(id,tenant_id,shipment_id,sales_order_line_id,item_id,quantity) VALUES($1,$2,$3,$4,$5,$6::numeric)").bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind(line.sales_order_line_id).bind(source.get::<Uuid,_>("item_id")).bind(&line.quantity).execute(&mut *tx).await.is_err(){return error(StatusCode::CONFLICT,"duplicate or invalid shipment order line");}
    }
    let b = json!({"id":id,"shipment_number":i.shipment_number.trim(),"status":"DRAFT","line_count":i.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "shipment.created",
        "sales_shipment",
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, b.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(b)).into_response()
}
async fn post_shipment(State(s): State<AppState>, h: HeaderMap, Path(id): Path<Uuid>) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.create").await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p =
        match domain::authorize_in_transaction(&h, &mut tx, "fulfillment.shipments.create").await {
            Ok(v) => v,
            Err(c) => return error(c, "authorization failed"),
        };
    let req = json!({"action":"post_shipment","id":id});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let header=sqlx::query("SELECT sales_order_id,warehouse_id,status FROM sales_shipments WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let Ok(Some(hdr)) = header else {
        return error(StatusCode::NOT_FOUND, "shipment not found");
    };
    if hdr.get::<String, _>("status") != "DRAFT" {
        return error(StatusCode::CONFLICT, "only draft shipments can be posted");
    }
    let order_id: Uuid = hdr.get("sales_order_id");
    let warehouse: Uuid = hdr.get("warehouse_id");
    let order =
        sqlx::query("SELECT status FROM sales_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(p.tenant_id)
            .bind(order_id)
            .fetch_optional(&mut *tx)
            .await;
    if !matches!(order,Ok(Some(ref row)) if row.get::<String,_>("status")=="CONFIRMED") {
        return error(
            StatusCode::CONFLICT,
            "sales order must remain confirmed while shipment posts",
        );
    }
    let lines=sqlx::query("SELECT id,sales_order_line_id,item_id,quantity::text FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2 ORDER BY id FOR UPDATE").bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    let Ok(lines) = lines else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "shipment lines unavailable",
        );
    };
    if lines.is_empty() {
        return error(StatusCode::CONFLICT, "shipment has no lines");
    }
    for line in &lines {
        let line_id: Uuid = line.get("id");
        let order_line: Uuid = line.get("sales_order_line_id");
        let item: Uuid = line.get("item_id");
        let amount: String = line.get("quantity");
        let availability=sqlx::query("SELECT l.item_id=$4 AND $5::numeric <= l.quantity-COALESCE((SELECT SUM(sl.quantity) FROM sales_shipment_lines sl JOIN sales_shipments sh ON sh.tenant_id=sl.tenant_id AND sh.id=sl.shipment_id WHERE sl.tenant_id=l.tenant_id AND sl.sales_order_line_id=l.id AND sh.status='POSTED'),0) AS allowed FROM sales_order_lines l WHERE l.tenant_id=$1 AND l.sales_order_id=$2 AND l.id=$3 FOR UPDATE OF l")
   .bind(p.tenant_id).bind(order_id).bind(order_line).bind(item).bind(&amount).fetch_optional(&mut *tx).await;
        if !matches!(availability,Ok(Some(ref r)) if r.get::<bool,_>("allowed")) {
            return error(
                StatusCode::CONFLICT,
                "shipment exceeds remaining sales order quantity or item does not match",
            );
        }
        let movement=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,'ISSUE','OUT',$5::numeric,'SALES_SHIPMENT',$6,$7) RETURNING id")
   .bind(Uuid::new_v4()).bind(p.tenant_id).bind(warehouse).bind(item).bind(&amount).bind(id.to_string()).bind(p.user_id).fetch_one(&mut *tx).await;
        let movement_id: Uuid = match movement {
            Ok(r) => r.get("id"),
            Err(_) => {
                return error(
                    StatusCode::CONFLICT,
                    "insufficient stock or outbound movement rejected",
                );
            }
        };
        if sqlx::query(
            "UPDATE sales_shipment_lines SET stock_movement_id=$1 WHERE tenant_id=$2 AND id=$3",
        )
        .bind(movement_id)
        .bind(p.tenant_id)
        .bind(line_id)
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "shipment movement link failed",
            );
        }
    }
    if sqlx::query(
        "UPDATE sales_shipments SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2",
    )
    .bind(p.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "shipment state update failed",
        );
    }
    let b = json!({"id":id,"status":"POSTED","line_count":lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "shipment.posted",
        "sales_shipment",
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, b.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(b)).into_response()
}
async fn list_sales_returns(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_return_headers(s,h,"sales.returns.read","SELECT id,return_number,sales_order_id,shipment_id,reason,status,created_at::text FROM sales_returns WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_purchase_returns(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_return_headers(s,h,"procurement.returns.read","SELECT id,return_number,purchase_order_id,goods_receipt_id,reason,status,created_at::text FROM purchase_returns WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_return_headers(
    s: AppState,
    h: HeaderMap,
    permission: &'static str,
    sql: &'static str,
) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let rows = sqlx::query(sql).bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    let mut v = serde_json::Map::new();
                    for col in r.columns() {
                        let n = col.name();
                        if let Ok(x) = r.try_get::<String, _>(n) {
                            v.insert(n.to_owned(), json!(x));
                        } else if let Ok(x) = r.try_get::<Uuid, _>(n) {
                            v.insert(n.to_owned(), json!(x));
                        }
                    }
                    Value::Object(v)
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}
async fn create_sales_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ReturnInput>,
) -> Response {
    create_return(s, h, i, "sales.returns.create", true).await
}
async fn create_purchase_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ReturnInput>,
) -> Response {
    create_return(s, h, i, "procurement.returns.create", false).await
}
async fn create_return(
    s: AppState,
    h: HeaderMap,
    i: ReturnInput,
    permission: &'static str,
    is_sales: bool,
) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required"),
    };
    if i.return_number.trim().is_empty()
        || i.return_number.trim().chars().count() > 48
        || i.reason.trim().is_empty()
        || i.reason.trim().chars().count() > 255
        || i.lines.is_empty()
        || i.lines.len() > 500
        || i.lines.iter().any(|l| !qty(&l.quantity))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "return number, reason and positive quantity lines are required",
        );
    }
    let req = match serde_json::to_value(&i) {
        Ok(v) => v,
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let source_table = if is_sales {
        "sales_shipments"
    } else {
        "goods_receipts"
    };
    let source = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id,status,{} FROM {} WHERE tenant_id=$1 AND id=$2 FOR UPDATE",
        if is_sales {
            "sales_order_id"
        } else {
            "purchase_order_id"
        },
        source_table
    )))
    .bind(p.tenant_id)
    .bind(i.source_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(src)) = source else {
        return error(
            StatusCode::CONFLICT,
            "source shipment or goods receipt not found",
        );
    };
    if src.get::<String, _>("status") != "POSTED" {
        return error(
            StatusCode::CONFLICT,
            "returns require a posted source document",
        );
    }
    let parent: Uuid = src.get(if is_sales {
        "sales_order_id"
    } else {
        "purchase_order_id"
    });
    let id = Uuid::new_v4();
    let sql = if is_sales {
        "INSERT INTO sales_returns(id,tenant_id,sales_order_id,shipment_id,return_number,reason,created_by) VALUES($1,$2,$3,$4,$5,$6,$7)"
    } else {
        "INSERT INTO purchase_returns(id,tenant_id,purchase_order_id,goods_receipt_id,return_number,reason,created_by) VALUES($1,$2,$3,$4,$5,$6,$7)"
    };
    if sqlx::query(sql)
        .bind(id)
        .bind(p.tenant_id)
        .bind(parent)
        .bind(i.source_id)
        .bind(i.return_number.trim())
        .bind(i.reason.trim())
        .bind(p.user_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return error(
            StatusCode::CONFLICT,
            "return number or header violates tenant constraints",
        );
    }
    for line in &i.lines {
        let (table, idcol, select) = if is_sales {
            (
                "sales_shipment_lines",
                "shipment_line_id",
                "SELECT item_id FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2 AND id=$3",
            )
        } else {
            (
                "goods_receipt_lines",
                "goods_receipt_line_id",
                "SELECT item_id,warehouse_id FROM goods_receipt_lines WHERE tenant_id=$1 AND goods_receipt_id=$2 AND id=$3",
            )
        };
        let source_line = sqlx::query(select)
            .bind(p.tenant_id)
            .bind(i.source_id)
            .bind(line.source_line_id)
            .fetch_optional(&mut *tx)
            .await;
        let Ok(Some(source_line)) = source_line else {
            return error(
                StatusCode::CONFLICT,
                "return line does not belong to the source document",
            );
        };
        let item: Uuid = source_line.get("item_id");
        let ins = if is_sales {
            sqlx::query("INSERT INTO sales_return_lines(id,tenant_id,return_id,shipment_line_id,item_id,quantity) VALUES($1,$2,$3,$4,$5,$6::numeric)").bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind(line.source_line_id).bind(item).bind(&line.quantity).execute(&mut *tx).await
        } else {
            let warehouse: Uuid = source_line.get("warehouse_id");
            sqlx::query("INSERT INTO purchase_return_lines(id,tenant_id,return_id,goods_receipt_line_id,item_id,warehouse_id,quantity) VALUES($1,$2,$3,$4,$5,$6,$7::numeric)").bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind(line.source_line_id).bind(item).bind(warehouse).bind(&line.quantity).execute(&mut *tx).await
        };
        if ins.is_err() {
            let _ = table;
            let _ = idcol;
            return error(StatusCode::CONFLICT, "duplicate or invalid return line");
        }
    }
    let b = json!({"id":id,"return_number":i.return_number.trim(),"status":"DRAFT","line_count":i.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        if is_sales {
            "sales_return.created"
        } else {
            "purchase_return.created"
        },
        if is_sales {
            "sales_return"
        } else {
            "purchase_return"
        },
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, b.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(b)).into_response()
}
async fn post_sales_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    post_return(
        s,
        h,
        id,
        "sales_returns",
        "sales_return_lines",
        "sales.returns.create",
        true,
    )
    .await
}
async fn post_purchase_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    post_return(
        s,
        h,
        id,
        "purchase_returns",
        "purchase_return_lines",
        "procurement.returns.create",
        false,
    )
    .await
}
async fn post_return(
    s: AppState,
    h: HeaderMap,
    id: Uuid,
    table: &'static str,
    line_table: &'static str,
    permission: &'static str,
    is_sales: bool,
) -> Response {
    let Some(pool) = s.database else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return error(c, "Idempotency-Key required"),
    };
    let mut tx = match begin(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return error(c, "database unavailable"),
    };
    let p = match domain::authorize_in_transaction(&h, &mut tx, permission).await {
        Ok(v) => v,
        Err(c) => return error(c, "authorization failed"),
    };
    let req = json!({"action":"post_return","id":id,"kind":table});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return error(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(st, b) = claim {
        return (StatusCode::from_u16(st).unwrap_or(StatusCode::OK), Json(b)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else {
        unreachable!()
    };
    let source_col = if is_sales {
        "shipment_id"
    } else {
        "goods_receipt_id"
    };
    let source_table = if is_sales {
        "sales_shipments"
    } else {
        "goods_receipts"
    };
    let header = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {source_col},status FROM {table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )))
    .bind(p.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(hdr)) = header else {
        return error(StatusCode::NOT_FOUND, "return document not found");
    };
    if hdr.get::<String, _>("status") != "DRAFT" {
        return error(StatusCode::CONFLICT, "only draft returns can be posted");
    };
    let source_id: Uuid = hdr.get(source_col);
    let source = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM {source_table} WHERE tenant_id=$1 AND id=$2 FOR UPDATE"
    )))
    .bind(p.tenant_id)
    .bind(source_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some(src)) = source else {
        return error(StatusCode::CONFLICT, "source document missing");
    };
    if src.get::<String, _>("status") != "POSTED" {
        return error(StatusCode::CONFLICT, "source document is not posted");
    };
    let source_line_col = if is_sales {
        "shipment_line_id"
    } else {
        "goods_receipt_line_id"
    };
    let lines = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id,{source_line_col},item_id,quantity::text AS quantity FROM {line_table} WHERE tenant_id=$1 AND return_id=$2 ORDER BY id FOR UPDATE"
    )))
    .bind(p.tenant_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await;
    let Ok(lines) = lines else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "return lines unavailable");
    };
    if lines.is_empty() {
        return error(StatusCode::CONFLICT, "return has no lines");
    };
    for line in &lines {
        let source_line_id: Uuid = line.get(if is_sales {
            "shipment_line_id"
        } else {
            "goods_receipt_line_id"
        });
        let item: Uuid = line.get("item_id");
        let amount: String = line.get("quantity");
        let (source_lines_table, quantity_col, ref_col) = if is_sales {
            ("sales_shipment_lines", "quantity", "shipment_id")
        } else {
            ("goods_receipt_lines", "quantity", "goods_receipt_id")
        };
        let original=sqlx::query(sqlx::AssertSqlSafe(format!("SELECT quantity::text,item_id{} FROM {} WHERE tenant_id=$1 AND id=$2 AND {}=$3 FOR UPDATE",if is_sales{""}else{",warehouse_id"},source_lines_table,ref_col)))
    .bind(p.tenant_id).bind(source_line_id).bind(source_id).fetch_optional(&mut *tx).await;
        let Ok(Some(orig)) = original else {
            return error(StatusCode::CONFLICT, "return source line not found");
        };
        let original_qty: String = orig.get(quantity_col);
        if orig.get::<Uuid, _>("item_id") != item {
            return error(
                StatusCode::CONFLICT,
                "return item does not match the source line",
            );
        };
        let returned=sqlx::query_scalar::<_,String>(sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(rl.quantity),0)::text FROM {} rl JOIN {} rh ON rh.tenant_id=rl.tenant_id AND rh.id=rl.return_id WHERE rl.tenant_id=$1 AND rl.{}=$2 AND rh.status='POSTED'",line_table,table,if is_sales{"shipment_line_id"}else{"goods_receipt_line_id"})))
    .bind(p.tenant_id).bind(source_line_id).fetch_one(&mut *tx).await;
        let Ok(returned) = returned else {
            return error(StatusCode::SERVICE_UNAVAILABLE, "prior returns unavailable");
        };
        let allowed =
            sqlx::query_scalar::<_, bool>("SELECT $1::numeric <= $2::numeric-$3::numeric")
                .bind(&amount)
                .bind(&original_qty)
                .bind(&returned)
                .fetch_one(&mut *tx)
                .await;
        if !matches!(allowed, Ok(true)) {
            return error(
                StatusCode::CONFLICT,
                "return quantity exceeds unreturned source quantity",
            );
        };
        let warehouse_id = if is_sales {
            src.get::<Uuid, _>("warehouse_id")
        } else {
            orig.get::<Uuid, _>("warehouse_id")
        };
        let movement_type = if is_sales { "RECEIPT" } else { "ISSUE" };
        let direction = if is_sales { "IN" } else { "OUT" };
        let movement=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::numeric,$8,$9,$10) RETURNING id")
   .bind(Uuid::new_v4()).bind(p.tenant_id).bind(warehouse_id).bind(item).bind(movement_type).bind(direction).bind(&amount)
   .bind(if is_sales{"SALES_RETURN"}else{"PURCHASE_RETURN"}).bind(id.to_string()).bind(p.user_id).fetch_one(&mut *tx).await;
        let movement_id: Uuid = match movement {
            Ok(r) => r.get("id"),
            Err(_) => {
                return error(
                    StatusCode::CONFLICT,
                    "return stock movement rejected by stock balance",
                );
            }
        };
        if sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {line_table} SET stock_movement_id=$1 WHERE tenant_id=$2 AND id=$3"
        )))
        .bind(movement_id)
        .bind(p.tenant_id)
        .bind(line.get::<Uuid, _>("id"))
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "return movement link failed",
            );
        };
    }
    if sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {table} SET status='POSTED',posted_at=now() WHERE tenant_id=$1 AND id=$2"
    )))
    .bind(p.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "return state update failed",
        );
    };
    let b = json!({"id":id,"status":"POSTED","line_count":lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        if is_sales {
            "sales_return.posted"
        } else {
            "purchase_return.posted"
        },
        table,
        id,
        b.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, b.clone())
            .await
            .is_err()
    {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    };
    if tx.commit().await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    (StatusCode::OK, Json(b)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{connect_pools, seed_identity, seed_stock_receipt, send_json};

    #[test]
    fn fulfillment_quantities_require_positive_fixed_precision_decimals() {
        assert!(qty("1.2500"));
        assert!(!qty("0"));
        assert!(!qty("-1"));
        assert!(!qty("1.00000"));
        assert!(!qty("1e4"));
    }

    #[tokio::test]
    async fn shipments_and_sales_returns_enforce_caps_idempotency_and_tenant_isolation() {
        use axum::{Router, http::Method};
        use sqlx::Row;

        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "fulfillment-routes",
            &[
                "fulfillment.shipments.create",
                "fulfillment.shipments.read",
                "sales.returns.create",
                "sales.returns.read",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let user = identity.user;
        let token = identity.token.clone();

        let warehouse = Uuid::new_v4();
        let item = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let order = Uuid::new_v4();
        let order_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Fulfillment warehouse')",
        )
        .bind(warehouse)
        .bind(tenant)
        .bind(format!("WH-{warehouse}"))
        .execute(&admin)
        .await
        .expect("seed warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Widget','EA')",
        )
        .bind(item)
        .bind(tenant)
        .bind(format!("SKU-{item}"))
        .execute(&admin)
        .await
        .expect("seed inventory item");
        seed_stock_receipt(&admin, tenant, warehouse, item, user, "20").await;
        sqlx::query(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,$3,'Fulfillment customer')",
        )
        .bind(customer)
        .bind(tenant)
        .bind(customer.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed customer");
        sqlx::query(
            "INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','CONFIRMED',$5)",
        )
        .bind(order)
        .bind(tenant)
        .bind(customer)
        .bind(format!("SO-{order}"))
        .bind(user)
        .execute(&admin)
        .await
        .expect("seed confirmed sales order");
        sqlx::query(
            "INSERT INTO sales_order_lines(id,tenant_id,sales_order_id,line_number,item_id,quantity,unit_price)
             VALUES($1,$2,$3,1,$4,10,5)",
        )
        .bind(order_line)
        .bind(tenant)
        .bind(order)
        .bind(item)
        .execute(&admin)
        .await
        .expect("seed sales order line");

        let tenant_b = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        let warehouse_b = Uuid::new_v4();
        let item_b = Uuid::new_v4();
        let customer_b = Uuid::new_v4();
        let order_b = Uuid::new_v4();
        let order_line_b = Uuid::new_v4();
        let shipment_b = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,'Fulfillment tenant B',$2)")
            .bind(tenant_b)
            .bind(format!("fulfillment-b-{tenant_b}"))
            .execute(&admin)
            .await
            .expect("seed isolated tenant B");
        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','Tenant B user')",
        )
        .bind(user_b)
        .bind(tenant_b)
        .bind(format!("{user_b}@example.test"))
        .execute(&admin)
        .await
        .expect("seed tenant B user");
        sqlx::query(
            "INSERT INTO warehouses(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B warehouse')",
        )
        .bind(warehouse_b)
        .bind(tenant_b)
        .bind(warehouse_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B warehouse");
        sqlx::query(
            "INSERT INTO inventory_items(id,tenant_id,sku,name,base_uom) VALUES($1,$2,$3,'Widget','EA')",
        )
        .bind(item_b)
        .bind(tenant_b)
        .bind(format!("SKU-B-{item_b}"))
        .execute(&admin)
        .await
        .expect("seed tenant B item");
        sqlx::query(
            "INSERT INTO customers(id,tenant_id,code,name) VALUES($1,$2,$3,'Tenant B customer')",
        )
        .bind(customer_b)
        .bind(tenant_b)
        .bind(customer_b.simple().to_string())
        .execute(&admin)
        .await
        .expect("seed tenant B customer");
        sqlx::query(
            "INSERT INTO sales_orders(id,tenant_id,customer_id,order_number,currency,status,created_by)
             VALUES($1,$2,$3,$4,'MMK','CONFIRMED',$5)",
        )
        .bind(order_b)
        .bind(tenant_b)
        .bind(customer_b)
        .bind(format!("SO-B-{order_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B sales order");
        sqlx::query(
            "INSERT INTO sales_order_lines(id,tenant_id,sales_order_id,line_number,item_id,quantity,unit_price)
             VALUES($1,$2,$3,1,$4,5,5)",
        )
        .bind(order_line_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(item_b)
        .execute(&admin)
        .await
        .expect("seed tenant B sales order line");
        sqlx::query(
            "INSERT INTO sales_shipments(id,tenant_id,sales_order_id,warehouse_id,shipment_number,created_by)
             VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(shipment_b)
        .bind(tenant_b)
        .bind(order_b)
        .bind(warehouse_b)
        .bind(format!("FF-SHIP-B-{shipment_b}"))
        .bind(user_b)
        .execute(&admin)
        .await
        .expect("seed tenant B draft shipment");
        let shipment_b_line = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO sales_shipment_lines(id,tenant_id,shipment_id,sales_order_line_id,item_id,quantity)
             VALUES($1,$2,$3,$4,$5,5)",
        )
        .bind(shipment_b_line)
        .bind(tenant_b)
        .bind(shipment_b)
        .bind(order_line_b)
        .bind(item_b)
        .execute(&admin)
        .await
        .expect("seed tenant B shipment line");

        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        let shipment_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-SHIP-{order}"),
            "lines": [{"sales_order_line_id": order_line, "quantity": "8"}]
        });
        let (status, created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-001"),
            Some(shipment_payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["status"], "DRAFT");
        let shipment = created["id"].as_str().expect("shipment id").to_owned();

        let (replay_status, replayed) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-001"),
            Some(shipment_payload.clone()),
        )
        .await;
        assert_eq!(replay_status, StatusCode::CREATED);
        assert_eq!(replayed["id"], created["id"]);

        let (duplicate_status, _) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-002"),
            Some(shipment_payload),
        )
        .await;
        assert_eq!(
            duplicate_status,
            StatusCode::CONFLICT,
            "a new key must not bypass the unique shipment number"
        );
        let shipment_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sales_shipments WHERE tenant_id=$1 AND shipment_number=$2",
        )
        .bind(tenant)
        .bind(format!("FF-SHIP-{order}"))
        .fetch_one(&admin)
        .await
        .expect("count created shipments");
        let created_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='shipment.created' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("count shipment creation audits");
        assert_eq!(shipment_count, 1);
        assert_eq!(created_audits, 1);

        let post_uri = format!("/fulfillment/shipments/{shipment}/post");
        let (post_status, posted) = send_json(
            &app,
            Method::POST,
            &post_uri,
            &token,
            Some("ff-ship-post-001"),
            None,
        )
        .await;
        assert_eq!(post_status, StatusCode::OK);
        assert_eq!(posted["status"], "POSTED");
        let (post_replay_status, post_replayed) = send_json(
            &app,
            Method::POST,
            &post_uri,
            &token,
            Some("ff-ship-post-001"),
            None,
        )
        .await;
        assert_eq!(post_replay_status, StatusCode::OK);
        assert_eq!(post_replayed["id"], posted["id"]);
        let post_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='shipment.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("count shipment posting audits");
        assert_eq!(post_audits, 1);
        let balance: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after shipment");
        assert_eq!(balance, "12.0000");

        let second_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-OVER-{}", order.simple()),
            "lines": [{"sales_order_line_id": order_line, "quantity": "3"}]
        });
        let (over_status, over_created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-over-001"),
            Some(second_payload),
        )
        .await;
        assert_eq!(over_status, StatusCode::CREATED);
        let over_shipment = over_created["id"].as_str().expect("over shipment id");
        let (over_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{over_shipment}/post"),
            &token,
            Some("ff-ship-post-over-001"),
            None,
        )
        .await;
        assert_eq!(
            over_post_status,
            StatusCode::CONFLICT,
            "shipment quantity must not exceed remaining confirmed order quantity"
        );
        let balance_after_over: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected shipment");
        assert_eq!(balance_after_over, "12.0000");

        let exact_payload = json!({
            "sales_order_id": order,
            "warehouse_id": warehouse,
            "shipment_number": format!("FF-EXACT-{}", order.simple()),
            "lines": [{"sales_order_line_id": order_line, "quantity": "2"}]
        });
        let (exact_status, exact_created) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-exact-001"),
            Some(exact_payload),
        )
        .await;
        assert_eq!(exact_status, StatusCode::CREATED);
        let exact_shipment = exact_created["id"].as_str().expect("exact shipment id");
        let (exact_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{exact_shipment}/post"),
            &token,
            Some("ff-ship-post-exact-001"),
            None,
        )
        .await;
        assert_eq!(exact_post_status, StatusCode::OK);
        let balance_after_exact: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after exact shipment");
        assert_eq!(balance_after_exact, "10.0000");

        let shipment_line: Uuid = sqlx::query_scalar(
            "SELECT id FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2::uuid",
        )
        .bind(tenant)
        .bind(&shipment)
        .fetch_one(&admin)
        .await
        .expect("read posted shipment line id");
        let return_payload = json!({
            "source_id": shipment,
            "return_number": format!("SR-{shipment}"),
            "reason": "damaged in transit",
            "lines": [{"source_line_id": shipment_line, "quantity": "5"}]
        });
        let (return_status, created_return) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-001"),
            Some(return_payload.clone()),
        )
        .await;
        assert_eq!(return_status, StatusCode::CREATED);
        let return_id = created_return["id"]
            .as_str()
            .expect("sales return id")
            .to_owned();
        let (return_replay_status, return_replayed) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-001"),
            Some(return_payload),
        )
        .await;
        assert_eq!(return_replay_status, StatusCode::CREATED);
        assert_eq!(return_replayed["id"], created_return["id"]);
        let return_created_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='sales_return.created' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count sales return creation audits");
        assert_eq!(return_created_audits, 1);

        let return_post_uri = format!("/sales/returns/{return_id}/post");
        let (return_post_status, return_posted) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_post_status, StatusCode::OK);
        assert_eq!(return_posted["status"], "POSTED");
        let (return_post_replay_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-001"),
            None,
        )
        .await;
        assert_eq!(return_post_replay_status, StatusCode::OK);
        let (return_repost_status, _) = send_json(
            &app,
            Method::POST,
            &return_post_uri,
            &token,
            Some("ff-sr-post-new-key-001"),
            None,
        )
        .await;
        assert_eq!(
            return_repost_status,
            StatusCode::CONFLICT,
            "already posted returns reject a new idempotency key"
        );
        let return_post_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events
             WHERE tenant_id=$1 AND action='sales_return.posted' AND entity_id=$2",
        )
        .bind(tenant)
        .bind(&return_id)
        .fetch_one(&admin)
        .await
        .expect("count sales return posting audits");
        assert_eq!(return_post_audits, 1);
        let balance_after_return: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after sales return");
        assert_eq!(balance_after_return, "15.0000");

        let over_return_payload = json!({
            "source_id": shipment,
            "return_number": format!("SR-OVER-{shipment}"),
            "reason": "second return exceeds original quantity",
            "lines": [{"source_line_id": shipment_line, "quantity": "4"}]
        });
        let (over_return_status, over_return) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-over-001"),
            Some(over_return_payload),
        )
        .await;
        assert_eq!(over_return_status, StatusCode::CREATED);
        let over_return_id = over_return["id"]
            .as_str()
            .expect("over return id")
            .to_owned();
        let (over_return_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/sales/returns/{over_return_id}/post"),
            &token,
            Some("ff-sr-post-over-001"),
            None,
        )
        .await;
        assert_eq!(
            over_return_post_status,
            StatusCode::CONFLICT,
            "return quantity must not exceed unreturned source quantity"
        );
        let return_state =
            sqlx::query("SELECT status FROM sales_returns WHERE tenant_id=$1 AND id=$2")
                .bind(tenant)
                .bind(&over_return_id)
                .fetch_one(&admin)
                .await
                .expect("read rejected return state");
        assert_eq!(return_state.get::<String, _>("status"), "DRAFT");
        let balance_after_rejected_return: String = sqlx::query_scalar(
            "SELECT quantity_on_hand::text FROM stock_balances
             WHERE tenant_id=$1 AND warehouse_id=$2 AND item_id=$3",
        )
        .bind(tenant)
        .bind(warehouse)
        .bind(item)
        .fetch_one(&admin)
        .await
        .expect("read stock balance after rejected return");
        assert_eq!(balance_after_rejected_return, "15.0000");

        let (list_status, listed) = send_json(
            &app,
            Method::GET,
            "/fulfillment/shipments",
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(list_status, StatusCode::OK);
        let listed_items = listed.as_array().expect("shipment list array");
        assert_eq!(listed_items.len(), 3);
        assert!(
            listed_items
                .iter()
                .all(|entry| entry["id"] != json!(shipment_b.to_string())),
            "tenant A must not see tenant B shipments"
        );
        let (foreign_post_status, _) = send_json(
            &app,
            Method::POST,
            &format!("/fulfillment/shipments/{shipment_b}/post"),
            &token,
            Some("ff-ship-post-foreign-001"),
            None,
        )
        .await;
        assert_eq!(foreign_post_status, StatusCode::NOT_FOUND);
        let (foreign_create_status, _) = send_json(
            &app,
            Method::POST,
            "/fulfillment/shipments",
            &token,
            Some("ff-ship-create-foreign-001"),
            Some(json!({
                "sales_order_id": order_b,
                "warehouse_id": warehouse,
                "shipment_number": format!("FF-FOREIGN-{}", order.simple()),
                "lines": [{"sales_order_line_id": order_line_b, "quantity": "1"}]
            })),
        )
        .await;
        assert_eq!(foreign_create_status, StatusCode::CONFLICT);
        let (foreign_return_status, _) = send_json(
            &app,
            Method::POST,
            "/sales/returns",
            &token,
            Some("ff-sr-create-foreign-001"),
            Some(json!({
                "source_id": shipment_b,
                "return_number": format!("SR-FOREIGN-{shipment}"),
                "reason": "foreign source",
                "lines": [{"source_line_id": shipment_b_line, "quantity": "1"}]
            })),
        )
        .await;
        assert_eq!(foreign_return_status, StatusCode::CONFLICT);
        let tenant_b_balances: i64 =
            sqlx::query_scalar("SELECT count(*) FROM stock_balances WHERE tenant_id=$1")
                .bind(tenant_b)
                .fetch_one(&admin)
                .await
                .expect("count tenant B stock balances");
        assert_eq!(tenant_b_balances, 0);

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }
}

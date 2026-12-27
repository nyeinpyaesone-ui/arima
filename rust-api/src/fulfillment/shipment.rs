use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

use super::{ShipmentInput, key, qty};

pub(super) async fn list_shipments(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.read").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "fulfillment.shipments.read") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let rows=sqlx::query("SELECT ss.id,ss.sales_order_id,ss.warehouse_id,ss.shipment_number,ss.status,ss.created_at::text,ss.posted_at::text,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',sl.id,'item_id',sl.item_id,'quantity',sl.quantity::text) ORDER BY sl.id) FROM sales_shipment_lines sl WHERE sl.tenant_id=ss.tenant_id AND sl.shipment_id=ss.id),'[]'::jsonb) AS lines FROM sales_shipments ss WHERE ss.tenant_id=$1 ORDER BY ss.created_at DESC LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"sales_order_id":r.get::<Uuid,_>("sales_order_id"),"warehouse_id":r.get::<Uuid,_>("warehouse_id"),"shipment_number":r.get::<String,_>("shipment_number"),"status":r.get::<String,_>("status"),"created_at":r.get::<String,_>("created_at"),"posted_at":r.get::<Option<String>,_>("posted_at"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
pub(super) async fn create_shipment(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ShipmentInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    if i.shipment_number.trim().is_empty()
        || i.lines.is_empty()
        || i.lines.len() > 500
        || i.lines.iter().any(|l| !qty(&l.quantity))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "shipment number and 1..=500 positive quantity lines are required",
        );
    }
    let req = match serde_json::to_value(&i) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "fulfillment.shipments.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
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
    let order =
        sqlx::query("SELECT status FROM sales_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
            .bind(p.tenant_id)
            .bind(i.sales_order_id)
            .fetch_optional(&mut *tx)
            .await;
    if !matches!(order,Ok(Some(ref r)) if r.get::<String,_>("status")=="CONFIRMED") {
        return domain::error_response(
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
        return domain::error_response(StatusCode::CONFLICT, "active warehouse not found");
    }
    let id = Uuid::new_v4();
    if sqlx::query("INSERT INTO sales_shipments(id,tenant_id,sales_order_id,warehouse_id,shipment_number,created_by) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(p.tenant_id).bind(i.sales_order_id).bind(i.warehouse_id).bind(i.shipment_number.trim()).bind(p.user_id).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"shipment number or header violates tenant constraints");}
    for line in &i.lines {
        let source=sqlx::query("SELECT item_id FROM sales_order_lines WHERE tenant_id=$1 AND sales_order_id=$2 AND id=$3").bind(p.tenant_id).bind(i.sales_order_id).bind(line.sales_order_line_id).fetch_optional(&mut *tx).await;
        let Ok(Some(source)) = source else {
            return domain::error_response(
                StatusCode::CONFLICT,
                "shipment line does not belong to the selected sales order",
            );
        };
        if sqlx::query("INSERT INTO sales_shipment_lines(id,tenant_id,shipment_id,sales_order_line_id,item_id,quantity) VALUES($1,$2,$3,$4,$5,$6::numeric)").bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind(line.sales_order_line_id).bind(source.get::<Uuid,_>("item_id")).bind(&line.quantity).execute(&mut *tx).await.is_err(){return domain::error_response(StatusCode::CONFLICT,"duplicate or invalid shipment order line");}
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(b)).into_response()
}
pub(super) async fn post_shipment(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::authorize(&h, &pool, "fulfillment.shipments.create").await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let idem = match key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required"),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, "fulfillment.shipments.create") {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"action":"post_shipment","id":id});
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
    let header=sqlx::query("SELECT sales_order_id,warehouse_id,status FROM sales_shipments WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let Ok(Some(hdr)) = header else {
        return domain::error_response(StatusCode::NOT_FOUND, "shipment not found");
    };
    if hdr.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft shipments can be posted");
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
        return domain::error_response(
            StatusCode::CONFLICT,
            "sales order must remain confirmed while shipment posts",
        );
    }
    let lines=sqlx::query("SELECT id,sales_order_line_id,item_id,quantity::text FROM sales_shipment_lines WHERE tenant_id=$1 AND shipment_id=$2 ORDER BY id FOR UPDATE").bind(p.tenant_id).bind(id).fetch_all(&mut *tx).await;
    let Ok(lines) = lines else {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "shipment lines unavailable",
        );
    };
    if lines.is_empty() {
        return domain::error_response(StatusCode::CONFLICT, "shipment has no lines");
    }
    for line in &lines {
        let line_id: Uuid = line.get("id");
        let order_line: Uuid = line.get("sales_order_line_id");
        let item: Uuid = line.get("item_id");
        let amount: String = line.get("quantity");
        let availability=sqlx::query("SELECT l.item_id=$4 AND $5::numeric <= l.quantity-COALESCE((SELECT SUM(sl.quantity) FROM sales_shipment_lines sl JOIN sales_shipments sh ON sh.tenant_id=sl.tenant_id AND sh.id=sl.shipment_id WHERE sl.tenant_id=l.tenant_id AND sl.sales_order_line_id=l.id AND sh.status='POSTED'),0) AS allowed FROM sales_order_lines l WHERE l.tenant_id=$1 AND l.sales_order_id=$2 AND l.id=$3 FOR UPDATE OF l")
   .bind(p.tenant_id).bind(order_id).bind(order_line).bind(item).bind(&amount).fetch_optional(&mut *tx).await;
        if !matches!(availability,Ok(Some(ref r)) if r.get::<bool,_>("allowed")) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "shipment exceeds remaining sales order quantity or item does not match",
            );
        }
        let movement=sqlx::query("INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by) VALUES($1,$2,$3,$4,'ISSUE','OUT',$5::numeric,'SALES_SHIPMENT',$6,$7) RETURNING id")
   .bind(Uuid::new_v4()).bind(p.tenant_id).bind(warehouse).bind(item).bind(&amount).bind(id.to_string()).bind(p.user_id).fetch_one(&mut *tx).await;
        let movement_id: Uuid = match movement {
            Ok(r) => r.get("id"),
            Err(_) => {
                return domain::error_response(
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
            return domain::error_response(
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
        return domain::error_response(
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(b)).into_response()
}

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::{Column, Row};
use uuid::Uuid;

use crate::{
    AppState,
    domain::{self, IdempotencyResult},
};

use super::{ReturnInput, key, qty};

pub(super) async fn list_sales_returns(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_return_headers(s,h,"sales.returns.read","SELECT id,return_number,sales_order_id,shipment_id,reason,status,created_at::text FROM sales_returns WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
pub(super) async fn list_purchase_returns(State(s): State<AppState>, h: HeaderMap) -> Response {
    list_return_headers(s,h,"procurement.returns.read","SELECT id,return_number,purchase_order_id,goods_receipt_id,reason,status,created_at::text FROM purchase_returns WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500").await
}
async fn list_return_headers(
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
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"),
    }
}
pub(super) async fn create_sales_return(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(i): Json<ReturnInput>,
) -> Response {
    create_return(s, h, i, "sales.returns.create", true).await
}
pub(super) async fn create_purchase_return(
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
    if i.return_number.trim().is_empty()
        || i.return_number.trim().chars().count() > 48
        || i.reason.trim().is_empty()
        || i.reason.trim().chars().count() > 255
        || i.lines.is_empty()
        || i.lines.len() > 500
        || i.lines.iter().any(|l| !qty(&l.quantity))
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "return number, reason and positive quantity lines are required",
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
    let p = match domain::authorize_principal(&p, permission) {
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
        return domain::error_response(
            StatusCode::CONFLICT,
            "source shipment or goods receipt not found",
        );
    };
    if src.get::<String, _>("status") != "POSTED" {
        return domain::error_response(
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
        return domain::error_response(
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
            return domain::error_response(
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
            return domain::error_response(
                StatusCode::CONFLICT,
                "duplicate or invalid return line",
            );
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
pub(super) async fn post_sales_return(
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
pub(super) async fn post_purchase_return(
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
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "database unavailable"),
    };
    let p = match domain::authorize_principal(&p, permission) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "authorization failed"),
    };
    let req = json!({"action":"post_return","id":id,"kind":table});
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
        return domain::error_response(StatusCode::NOT_FOUND, "return document not found");
    };
    if hdr.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft returns can be posted");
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
        return domain::error_response(StatusCode::CONFLICT, "source document missing");
    };
    if src.get::<String, _>("status") != "POSTED" {
        return domain::error_response(StatusCode::CONFLICT, "source document is not posted");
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
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "return lines unavailable");
    };
    if lines.is_empty() {
        return domain::error_response(StatusCode::CONFLICT, "return has no lines");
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
            return domain::error_response(StatusCode::CONFLICT, "return source line not found");
        };
        let original_qty: String = orig.get(quantity_col);
        if orig.get::<Uuid, _>("item_id") != item {
            return domain::error_response(
                StatusCode::CONFLICT,
                "return item does not match the source line",
            );
        };
        let returned=sqlx::query_scalar::<_,String>(sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(rl.quantity),0)::text FROM {} rl JOIN {} rh ON rh.tenant_id=rl.tenant_id AND rh.id=rl.return_id WHERE rl.tenant_id=$1 AND rl.{}=$2 AND rh.status='POSTED'",line_table,table,if is_sales{"shipment_line_id"}else{"goods_receipt_line_id"})))
    .bind(p.tenant_id).bind(source_line_id).fetch_one(&mut *tx).await;
        let Ok(returned) = returned else {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "prior returns unavailable",
            );
        };
        let allowed =
            sqlx::query_scalar::<_, bool>("SELECT $1::numeric <= $2::numeric-$3::numeric")
                .bind(&amount)
                .bind(&original_qty)
                .bind(&returned)
                .fetch_one(&mut *tx)
                .await;
        if !matches!(allowed, Ok(true)) {
            return domain::error_response(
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
                return domain::error_response(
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
            return domain::error_response(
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
        return domain::error_response(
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
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    };
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    (StatusCode::OK, Json(b)).into_response()
}

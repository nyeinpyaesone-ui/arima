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

use crate::{AppState, domain};

use crate::erp_common::{
    actor, actor_in_tx, begin, chrono_date_invalid, valid_nonnegative_percent,
};
use crate::validation::{positive_decimal, valid_text};

#[derive(Debug, Deserialize, Serialize)]
struct BomLineInput {
    component_item_id: Uuid,
    quantity: String,
    #[serde(default)]
    scrap_percent: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct BomInput {
    code: String,
    name: String,
    output_item_id: Uuid,
    output_quantity: String,
    lines: Vec<BomLineInput>,
}

#[derive(Debug, Deserialize, Serialize)]
struct WorkOrderInput {
    order_number: String,
    bom_id: Uuid,
    output_item_id: Uuid,
    planned_quantity: String,
    planned_start: Option<String>,
    planned_end: Option<String>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/manufacturing/boms", get(list_boms).post(create_bom))
        .route(
            "/manufacturing/boms/{id}/activate",
            axum::routing::post(activate_bom),
        )
        .route(
            "/manufacturing/work-orders",
            get(list_work_orders).post(create_work_order),
        )
        .route(
            "/manufacturing/work-orders/{id}/release",
            axum::routing::post(release_work_order),
        )
}

async fn list_boms(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.boms.read") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows=sqlx::query("SELECT b.id,b.code,b.name,b.output_item_id,b.output_quantity::text,b.status,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',l.id,'line_number',l.line_number,'component_item_id',l.component_item_id,'quantity',l.quantity::text,'scrap_percent',l.scrap_percent::text) ORDER BY l.line_number) FROM bill_of_material_lines l WHERE l.tenant_id=b.tenant_id AND l.bom_id=b.id),'[]'::jsonb) AS lines FROM bills_of_material b WHERE b.tenant_id=$1 ORDER BY b.code LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"output_item_id":r.get::<Uuid,_>("output_item_id"),"output_quantity":r.get::<String,_>("output_quantity"),"status":r.get::<String,_>("status"),"lines":r.get::<Value,_>("lines")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"bill of material query failed")
    }
}

async fn create_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<BomInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !valid_text(&input.code, 48)
        || !valid_text(&input.name, 180)
        || !positive_decimal(&input.output_quantity)
        || input.lines.is_empty()
        || input.lines.len() > 500
        || input.lines.iter().any(|l| {
            !positive_decimal(&l.quantity)
                || (!l.scrap_percent.is_empty() && !valid_nonnegative_percent(&l.scrap_percent))
        })
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "BOM header and component lines are invalid",
        );
    }
    if input
        .lines
        .iter()
        .any(|l| l.component_item_id == input.output_item_id)
    {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "BOM cannot directly consume its own output item",
        );
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.boms.create") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    // Verify the output item belongs to this tenant before inserting the BOM.
    let output_exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true)")
        .bind(p.tenant_id).bind(input.output_item_id).fetch_one(&mut *tx).await;
    if !matches!(output_exists, Ok(true)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM output item is not active in this tenant",
        );
    }
    let inserted=sqlx::query("INSERT INTO bills_of_material(id,tenant_id,code,name,output_item_id,output_quantity,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim()).bind(input.output_item_id).bind(&input.output_quantity).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM code or output item violates tenant constraints",
        );
    }
    for (index, line) in input.lines.iter().enumerate() {
        let exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true)")
            .bind(p.tenant_id).bind(line.component_item_id).fetch_one(&mut *tx).await;
        if !matches!(exists, Ok(true)) {
            return domain::error_response(
                StatusCode::CONFLICT,
                "BOM component item is not active in this tenant",
            );
        }
        let scrap = if line.scrap_percent.is_empty() {
            "0"
        } else {
            line.scrap_percent.as_str()
        };
        if sqlx::query("INSERT INTO bill_of_material_lines(id,tenant_id,bom_id,line_number,component_item_id,quantity,scrap_percent) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric)")
            .bind(Uuid::new_v4()).bind(p.tenant_id).bind(id).bind((index+1) as i32).bind(line.component_item_id).bind(&line.quantity).bind(scrap).execute(&mut *tx).await.is_err(){
            return domain::error_response(StatusCode::CONFLICT,"BOM component line violates constraints");
        }
    }
    let body =
        json!({"id":id,"code":input.code.trim(),"status":"DRAFT","line_count":input.lines.len()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.bom.created",
        "bill_of_material",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::ManufacturingBomCreated,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 201, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn activate_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.boms.activate").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let request = json!({"action":"activate_bom","id":id});
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.boms.activate") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    // Serialize BOM activations within a tenant so concurrent activations cannot create a cycle.
    if sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text,0))")
        .bind(p.tenant_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "BOM activation lock unavailable",
        );
    }
    let bom=sqlx::query("SELECT status,output_item_id FROM bills_of_material WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(id).fetch_optional(&mut *tx).await;
    let Ok(Some(bom)) = bom else {
        return domain::error_response(StatusCode::NOT_FOUND, "BOM not found");
    };
    if bom.get::<String, _>("status") != "DRAFT" {
        return domain::error_response(StatusCode::CONFLICT, "only draft BOMs can be activated");
    }
    let output_item_id: Uuid = bom.get("output_item_id");
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM bill_of_material_lines WHERE tenant_id=$1 AND bom_id=$2",
    )
    .bind(p.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(count,Ok(n) if n>0) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM must contain at least one component",
        );
    }
    let inactive=sqlx::query_scalar::<_,bool>("SELECT NOT EXISTS(SELECT 1 FROM inventory_items WHERE tenant_id=$1 AND id=$2 AND is_active=true) OR EXISTS(SELECT 1 FROM bill_of_material_lines l JOIN inventory_items i ON i.tenant_id=l.tenant_id AND i.id=l.component_item_id WHERE l.tenant_id=$1 AND l.bom_id=$3 AND i.is_active=false)")
        .bind(p.tenant_id).bind(output_item_id).bind(id).fetch_one(&mut *tx).await;
    if !matches!(inactive, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM output or component item is inactive in this tenant",
        );
    }
    let has_cycle=sqlx::query_scalar::<_,bool>(
        "WITH RECURSIVE descendants(item_id,path) AS (
            SELECT l.component_item_id, ARRAY[l.component_item_id]::uuid[]
            FROM bill_of_material_lines l WHERE l.tenant_id=$1 AND l.bom_id=$2
            UNION ALL
            SELECT child.component_item_id, d.path || child.component_item_id
            FROM descendants d
            JOIN bills_of_material active_bom
              ON active_bom.tenant_id=$1 AND active_bom.output_item_id=d.item_id AND active_bom.status='ACTIVE'
            JOIN bill_of_material_lines child
              ON child.tenant_id=active_bom.tenant_id AND child.bom_id=active_bom.id
            WHERE NOT child.component_item_id=ANY(d.path)
        )
        SELECT EXISTS(SELECT 1 FROM descendants WHERE item_id=$3)"
    ).bind(p.tenant_id).bind(id).bind(output_item_id).fetch_one(&mut *tx).await;
    if !matches!(has_cycle, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM would create a circular manufacturing dependency",
        );
    }
    if sqlx::query("UPDATE bills_of_material SET status='ACTIVE' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "BOM activation failed");
    }
    let body = json!({"id":id,"status":"ACTIVE"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.bom.activated",
        "bill_of_material",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::ManufacturingBomActivated,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 200, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

async fn list_work_orders(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.work_orders.read") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let rows=sqlx::query("SELECT id,order_number,bom_id,output_item_id,planned_quantity::text,completed_quantity::text,status,planned_start::text,planned_end::text FROM work_orders WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{
        Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"order_number":r.get::<String,_>("order_number"),"bom_id":r.get::<Uuid,_>("bom_id"),"output_item_id":r.get::<Uuid,_>("output_item_id"),"planned_quantity":r.get::<String,_>("planned_quantity"),"completed_quantity":r.get::<String,_>("completed_quantity"),"status":r.get::<String,_>("status"),"planned_start":r.get::<Option<String>,_>("planned_start"),"planned_end":r.get::<Option<String>,_>("planned_end")})).collect())).into_response(),
        Err(_)=>domain::error_response(StatusCode::SERVICE_UNAVAILABLE,"work order query failed")
    }
}

async fn create_work_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<WorkOrderInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !valid_text(&input.order_number, 48)
        || !positive_decimal(&input.planned_quantity)
        || input
            .planned_start
            .as_deref()
            .is_some_and(chrono_date_invalid)
        || input
            .planned_end
            .as_deref()
            .is_some_and(chrono_date_invalid)
    {
        return domain::error_response(StatusCode::BAD_REQUEST, "work order fields are invalid");
    }
    let request = match serde_json::to_value(&input) {
        Ok(v) => v,
        Err(_) => return domain::error_response(StatusCode::BAD_REQUEST, "invalid request"),
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.work_orders.create") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let bom=sqlx::query("SELECT output_item_id,status FROM bills_of_material WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(input.bom_id).fetch_optional(&mut *tx).await;
    let Ok(Some(bom)) = bom else {
        return domain::error_response(StatusCode::CONFLICT, "BOM not found in this tenant");
    };
    if bom.get::<Uuid, _>("output_item_id") != input.output_item_id
        || bom.get::<String, _>("status") != "ACTIVE"
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "work order requires an active matching BOM",
        );
    }
    let id = Uuid::new_v4();
    let inserted=sqlx::query("INSERT INTO work_orders(id,tenant_id,order_number,bom_id,output_item_id,planned_quantity,planned_start,planned_end,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,$8::date,$9)")
        .bind(id).bind(p.tenant_id).bind(input.order_number.trim()).bind(input.bom_id).bind(input.output_item_id).bind(&input.planned_quantity)
        .bind(input.planned_start.as_deref()).bind(input.planned_end.as_deref()).bind(p.user_id).execute(&mut *tx).await;
    if inserted.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "work order number or dates violate tenant constraints",
        );
    }
    let body = json!({"id":id,"order_number":input.order_number.trim(),"status":"PLANNED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.work_order.created",
        "work_order",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::ManufacturingWorkOrderCreated,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 201, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn release_work_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.work_orders.release").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let request = json!({"action":"release_work_order","id":id});
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.work_orders.release") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, key, &request).await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let row = sqlx::query("SELECT status FROM work_orders WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    let Ok(Some(row)) = row else {
        return domain::error_response(StatusCode::NOT_FOUND, "work order not found");
    };
    if row.get::<String, _>("status") != "PLANNED" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only planned work orders can be released",
        );
    }
    if sqlx::query("UPDATE work_orders SET status='RELEASED' WHERE tenant_id=$1 AND id=$2")
        .bind(p.tenant_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "work order release failed",
        );
    }
    let body = json!({"id":id,"status":"RELEASED"});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "manufacturing.work_order.released",
        "work_order",
        id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::ManufacturingWorkOrderReleased,
            id,
            body.clone(),
        )
        .await
        .is_err()
        || domain::complete_idempotency(&mut tx, idem, 200, body.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/outbox/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::OK, Json(body)).into_response()
}

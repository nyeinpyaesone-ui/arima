//! Manufacturing Planning module — BOM and work order management.
//! ADR-018: Manufacturing owner; routes under `/api/v1/manufacturing/bom`, `/api/v1/manufacturing/work-orders`.
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::validation::{positive_decimal, valid_text};
use crate::{AppState, domain};

async fn begin<'a>(
    pool: &'a PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, Response> {
    domain::begin_tenant_detailed(pool, tenant)
        .await
        .map_err(|(status, detail)| domain::error_response(status, detail))
}

async fn actor(
    headers: &HeaderMap,
    pool: &PgPool,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize(headers, pool, permission)
        .await
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

fn actor_in_tx(
    principal: &crate::auth::Principal,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize_principal(principal, permission)
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

// Strict shape checks; PostgreSQL performs authoritative date/time parsing.
fn chrono_date_invalid(value: &str) -> bool {
    value.len() != 10
        || value.as_bytes().get(4) != Some(&b'-')
        || value.as_bytes().get(7) != Some(&b'-')
        || !value
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

#[derive(Debug, Deserialize, Serialize)]
struct BomInput {
    item_code: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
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
        .route("/manufacturing/boms/{id}/activate", post(activate_bom))
        .route(
            "/manufacturing/work-orders",
            get(list_work_orders).post(create_work_order),
        )
        .route(
            "/manufacturing/work-orders/{id}/release",
            post(release_work_order),
        )
}

/// List all BOMs for the authenticated tenant.
#[allow(dead_code)]
async fn list_boms(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.bom.read").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let _ = actor_in_tx(&principal, "manufacturing.bom.read");
    let rows = sqlx::query("SELECT id, item_code, name, description, is_active FROM bills_of_material WHERE tenant_id=$1 ORDER BY item_code LIMIT 500")
        .bind(principal.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id":r.get::<Uuid,_>("id"),
                        "item_code":r.get::<String,_>("item_code"),
                        "name":r.get::<String,_>("name"),
                        "description":r.get::<Option<String>,_>("description"),
                        "is_active":r.get::<bool,_>("is_active")
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "BOM query failed"),
    }
}

/// Create a new BOM.
#[allow(dead_code)]
async fn create_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<BomInput>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.bom.create").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !valid_text(&input.item_code, 40) || !valid_text(&input.name, 200) {
        return domain::error_response(StatusCode::BAD_REQUEST, "BOM data validation failed");
    }
    let key = match domain::require_idempotency_key(&headers, "valid Idempotency-Key required") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.bom.create") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let idem = match domain::claim_idempotency_or_replay(
        &mut tx,
        p.tenant_id,
        key,
        &json!({"item_code":input.item_code}),
    )
    .await
    {
        Ok(value) => value,
        Err(response) => return response,
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO bills_of_material(id,tenant_id,item_code,name,description,is_active) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(p.tenant_id).bind(&input.item_code).bind(&input.name).bind(&input.description).bind(false).execute(&mut *tx).await;
    if inserted.is_err() || inserted.as_ref().is_ok_and(|r| r.rows_affected() != 1) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "BOM already exists or tenant violation",
        );
    }
    let body = json!({"id":id,"item_code":input.item_code,"name":input.name});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "bom.created",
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
            "audit/idempotency write failed",
        );
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    }
    (StatusCode::CREATED, Json(body)).into_response()
}

/// Activate a BOM.
#[allow(dead_code)]
async fn activate_bom(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bom_id): Path<Uuid>,
) -> Response {
    let pool = match domain::require_database(&state) {
        Ok(pool) => pool,
        Err(response) => return response,
    };
    let principal = match actor(&headers, &pool, "manufacturing.bom.update").await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut tx = match begin(&pool, principal.tenant_id).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let p = match actor_in_tx(&principal, "manufacturing.bom.update") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let body = json!({"bom_id":bom_id});
    let activated =
        sqlx::query("UPDATE bills_of_material SET is_active=true WHERE id=$1 AND tenant_id=$2")
            .bind(bom_id)
            .bind(p.tenant_id)
            .execute(&mut *tx)
            .await;
    match activated {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return domain::error_response(StatusCode::CONFLICT, "BOM not found in this tenant");
        }
        Err(_) => {
            return domain::error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "BOM activation failed",
            );
        }
    }
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "bom.activated",
        "bill_of_material",
        bom_id,
        body.clone(),
    )
    .await
    .is_err()
        || crate::outbox::emit(
            &mut tx,
            p.tenant_id,
            crate::domain_events::DomainEvent::ManufacturingBomActivated,
            bom_id,
            body.clone(),
        )
        .await
        .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        );
    }
    let _ = tx.commit().await;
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
    let rows = sqlx::query("SELECT id,order_number,bom_id,output_item_id,planned_quantity::text,completed_quantity::text,status,planned_start::text,planned_end::text FROM work_orders WHERE tenant_id=$1 ORDER BY created_at DESC LIMIT 500")
        .bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows {
        Ok(rows) => Json(Value::Array(rows.iter().map(|r| json!({"id":r.get::<Uuid,_>("id"),"order_number":r.get::<String,_>("order_number"),"bom_id":r.get::<Uuid,_>("bom_id"),"output_item_id":r.get::<Uuid,_>("output_item_id"),"planned_quantity":r.get::<String,_>("planned_quantity"),"completed_quantity":r.get::<String,_>("completed_quantity"),"status":r.get::<String,_>("status"),"planned_start":r.get::<Option<String>,_>("planned_start"),"planned_end":r.get::<Option<String>,_>("planned_end")})).collect())).into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "work order query failed"),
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
    let bom = sqlx::query("SELECT output_item_id,status FROM bills_of_material WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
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
    let inserted = sqlx::query("INSERT INTO work_orders(id,tenant_id,order_number,bom_id,output_item_id,planned_quantity,planned_start,planned_end,created_by) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::date,$8::date,$9)")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mfg_routes_covered() {
        let _ = routes();
    }
}

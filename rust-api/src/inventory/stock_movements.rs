//! Inventory-owned application interface for posting stock movements.
//!
//! Every write to `stock_movements` goes through [`record_stock_movement`] so
//! the Inventory module owns the movement invariants (active warehouse and
//! item, tenant scope, exact quantity/unit cost typing, valid movement/direction
//! pairs enforced by table constraints) and other modules call this interface
//! instead of issuing cross-module SQL. The `stock_movement_apply_balance`
//! trigger remains the final authority for updating `stock_balances`.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Parameters for a single owner-module stock movement insert.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NewStockMovement<'a> {
    pub warehouse_id: Uuid,
    pub item_id: Uuid,
    pub movement_type: &'a str,
    pub direction: &'a str,
    pub quantity: &'a str,
    pub unit_cost: Option<&'a str>,
    pub source_type: Option<&'a str>,
    pub source_id: Option<&'a str>,
    pub created_by: Uuid,
}

/// Insert one stock movement in the caller's tenant-scoped transaction.
///
/// Returns the generated movement id. Any database error (inactive warehouse
/// or item, insufficient balance, invalid movement/direction/quantity or unit
/// cost, missing FK) is surfaced as `sqlx::Error` so callers keep their
/// existing conflict/service-unavailable mappings.
pub(crate) async fn record_stock_movement(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    movement: NewStockMovement<'_>,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO stock_movements(id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,unit_cost,source_type,source_id,created_by)
         SELECT $1,$2,$3,$4,$5,$6,$7::numeric,$8::numeric,$9,$10,$11
         FROM warehouses w
         JOIN inventory_items i ON i.tenant_id = w.tenant_id
         WHERE w.tenant_id = $2 AND w.id = $3 AND w.is_active
           AND i.tenant_id = $2 AND i.id = $4 AND i.is_active
         RETURNING id",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(movement.warehouse_id)
    .bind(movement.item_id)
    .bind(movement.movement_type)
    .bind(movement.direction)
    .bind(movement.quantity)
    .bind(movement.unit_cost)
    .bind(movement.source_type)
    .bind(movement.source_id)
    .bind(movement.created_by)
    .fetch_one(&mut **tx)
    .await
}

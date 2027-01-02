//! Integrations-owned transactional outbox enqueue interface.
//!
//! Domain modules emit business events by calling this function inside their
//! own database transaction. The module owns the event contract (aggregate
//! identity and payload shape); the outbox table and delivery semantics are
//! owned by Integrations.

use serde_json::Value;
use sqlx::Postgres;
use uuid::Uuid;

use crate::domain_events::DomainEvent;

/// Insert one outbox row in the caller's transaction.
///
/// The insert is part of the caller's transaction so the domain mutation and
/// the event handoff commit or roll back atomically. Delivery is handled by the
/// outbox worker (at-least-once).
pub(crate) async fn enqueue(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    tenant: Uuid,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO integration_outbox(id,tenant_id,event_type,aggregate_type,aggregate_id,payload) VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(event_type)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Emit a domain event using the typed event registry.
///
/// This is the preferred way for domain modules to emit events - it uses
/// the typed `DomainEvent` enum and resolves to the canonical `.v1` event type.
pub(crate) async fn emit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    tenant: Uuid,
    event: DomainEvent,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    let event_type = crate::domain_events::canonical_event_type(event);
    let aggregate_type = crate::domain_events::aggregate_type(event);
    enqueue(
        tx,
        tenant,
        event_type,
        aggregate_type,
        aggregate_id,
        payload,
    )
    .await
}

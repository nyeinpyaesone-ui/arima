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

/// Emit a versioned domain event in the caller's transaction.
pub(crate) async fn emit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    tenant: Uuid,
    event: crate::domain_events::DomainEvent,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), sqlx::Error> {
    enqueue(
        tx,
        tenant,
        crate::domain_events::canonical_event_type(event),
        crate::domain_events::aggregate_type(event),
        aggregate_id,
        payload,
    )
    .await
}
        aggregate_id,
        payload,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain_events::{DomainEvent, resolve_event_type};
    use serde_json::json;
    use sqlx::Row;

    #[tokio::test]
    async fn emit_writes_canonical_event_type_and_aggregate_type() {
        let (admin, runtime) = crate::test_support::connect_pools().await;
        let tenant = Uuid::new_v4();
        sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,$2,$3)")
            .bind(tenant)
            .bind(format!("Outbox emit fixture {tenant}"))
            .bind(format!("outbox-emit-{tenant}"))
            .execute(&admin)
            .await
            .expect("create isolated tenant");

        let aggregate_id = Uuid::new_v4();
        let mut tx = runtime.begin().await.expect("begin runtime tx");
        crate::domain::set_tenant(&mut tx, tenant)
            .await
            .expect("set tenant");
        emit(
            &mut tx,
            tenant,
            DomainEvent::PeopleEmployeeCreated,
            aggregate_id,
            json!({"employee":"fixture"}),
        )
        .await
        .expect("emit canonical event");
        tx.commit().await.expect("commit");

        let row = sqlx::query(
            "SELECT event_type, aggregate_type FROM integration_outbox WHERE tenant_id=$1 AND aggregate_id=$2",
        )
        .bind(tenant)
        .bind(aggregate_id)
        .fetch_one(&admin)
        .await
        .expect("read emitted outbox row");
        let event_type: String = row.get("event_type");
        let aggregate_type: String = row.get("aggregate_type");
        assert_eq!(event_type, "people.employee.created.v1");
        assert_eq!(aggregate_type, "employee");
        assert_eq!(
            resolve_event_type(&event_type),
            Some(DomainEvent::PeopleEmployeeCreated)
        );

        sqlx::query("DELETE FROM integration_outbox WHERE tenant_id=$1")
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("clean up outbox fixture");
        sqlx::query("DELETE FROM tenants WHERE id=$1")
            .bind(tenant)
            .execute(&admin)
            .await
            .expect("clean up tenant fixture");
    }
}

use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use uuid::Uuid;

async fn seed_event(admin: &PgPool, tenant_id: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.integration_outbox          (id, tenant_id, event_type, aggregate_type, aggregate_id, payload)          VALUES ($1, $2, 'qualification.test', 'qualification', $3, $4)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(Uuid::new_v4())
    .bind(serde_json::json!({"source":"rust-outbox-integration-test"}))
    .execute(admin)
    .await
    .expect("admin must be able to seed an isolated outbox event");
    id
}

async fn claim(
    worker: &PgPool,
    tenant_id: Uuid,
    limit: i32,
    max_attempts: i32,
) -> Vec<(Uuid, Uuid, i32)> {
    sqlx::query(
        "SELECT id, lease_token, attempts          FROM public.arima_outbox_claim($1, $2, 30, $3)",
    )
    .bind(tenant_id)
    .bind(limit)
    .bind(max_attempts)
    .fetch_all(worker)
    .await
    .expect("dedicated worker role must be able to claim events")
    .into_iter()
    .map(|row| {
        (
            row.get::<Uuid, _>("id"),
            row.get::<Uuid, _>("lease_token"),
            row.get::<i32, _>("attempts"),
        )
    })
    .collect()
}

async fn ack(worker: &PgPool, tenant_id: Uuid, event_id: Uuid, token: Uuid) -> bool {
    sqlx::query_scalar("SELECT public.arima_outbox_ack($1, $2, $3)")
        .bind(tenant_id)
        .bind(event_id)
        .bind(token)
        .fetch_one(worker)
        .await
        .expect("worker acknowledgement function must execute")
}

async fn fail(
    worker: &PgPool,
    tenant_id: Uuid,
    event_id: Uuid,
    token: Uuid,
    max_attempts: i32,
) -> bool {
    sqlx::query_scalar("SELECT public.arima_outbox_fail($1, $2, $3, $4, $5, 1, 2)")
        .bind(tenant_id)
        .bind(event_id)
        .bind(token)
        .bind("integration-test delivery failure")
        .bind(max_attempts)
        .fetch_one(worker)
        .await
        .expect("worker retry function must execute")
}

#[tokio::test]
async fn outbox_worker_enforces_claim_fencing_retry_and_dead_letter() {
    let require = std::env::var("ARIMA_REQUIRE_OUTBOX_TEST").is_ok_and(|value| value == "1");
    let admin_url = match std::env::var("ARIMA_DB_ADMIN_URL") {
        Ok(value) => value,
        Err(_) if require => {
            panic!("ARIMA_DB_ADMIN_URL is required when ARIMA_REQUIRE_OUTBOX_TEST=1")
        }
        Err(_) => {
            eprintln!("skipping PostgreSQL outbox integration test: ARIMA_DB_ADMIN_URL is unset");
            return;
        }
    };
    let worker_url = match std::env::var("ARIMA_OUTBOX_DATABASE_URL") {
        Ok(value) => value,
        Err(_) if require => {
            panic!("ARIMA_OUTBOX_DATABASE_URL is required when ARIMA_REQUIRE_OUTBOX_TEST=1")
        }
        Err(_) => {
            eprintln!(
                "skipping PostgreSQL outbox integration test: ARIMA_OUTBOX_DATABASE_URL is unset"
            );
            return;
        }
    };

    let admin = PgPoolOptions::new()
        .max_connections(4)
        .connect(&admin_url)
        .await
        .expect("isolated PostgreSQL admin database must be available");
    let worker = PgPoolOptions::new()
        .max_connections(4)
        .connect(&worker_url)
        .await
        .expect("dedicated NOBYPASSRLS outbox worker database role must connect");

    // The worker must use the SECURITY DEFINER API, never direct table access.
    assert!(
        sqlx::query("SELECT id FROM public.integration_outbox LIMIT 1")
            .fetch_all(&worker)
            .await
            .is_err(),
        "worker must not read the outbox table directly"
    );
    assert!(
        sqlx::query("SELECT tenant_id FROM public.integration_outbox_tenants LIMIT 1")
            .fetch_all(&worker)
            .await
            .is_err(),
        "worker must not read the cross-tenant registry directly"
    );

    let tenant_id = Uuid::new_v4();
    sqlx::query("INSERT INTO public.tenants (id, name, slug) VALUES ($1, $2, $3)")
        .bind(tenant_id)
        .bind("Outbox qualification tenant")
        .bind(format!("outbox-qualification-{tenant_id}"))
        .execute(&admin)
        .await
        .expect("isolated tenant fixture must be created");

    // Two concurrent worker transactions must lease different events.
    let first_id = seed_event(&admin, tenant_id).await;
    let second_id = seed_event(&admin, tenant_id).await;
    let (first_claim, second_claim) = tokio::join!(
        claim(&worker, tenant_id, 1, 5),
        claim(&worker, tenant_id, 1, 5)
    );
    assert_eq!(first_claim.len(), 1);
    assert_eq!(second_claim.len(), 1);
    assert_ne!(first_claim[0].0, second_claim[0].0);
    assert!(
        [first_claim[0].0, second_claim[0].0].contains(&first_id)
            && [first_claim[0].0, second_claim[0].0].contains(&second_id)
    );

    // An expired lease may be reclaimed, but its old fencing token cannot ack.
    let (leased_id, stale_token, attempts) = first_claim[0];
    assert_eq!(attempts, 1);
    sqlx::query(
        "UPDATE public.integration_outbox          SET lease_expires_at = now() - interval '1 second'          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant_id)
    .bind(leased_id)
    .execute(&admin)
    .await
    .expect("admin must expire the disposable test lease");

    let reclaimed = claim(&worker, tenant_id, 1, 5).await;
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].0, leased_id);
    assert_eq!(reclaimed[0].2, 2);
    assert_ne!(reclaimed[0].1, stale_token);
    assert!(!ack(&worker, tenant_id, leased_id, stale_token).await);
    assert!(ack(&worker, tenant_id, leased_id, reclaimed[0].1).await);
    assert!(!ack(&worker, tenant_id, leased_id, reclaimed[0].1).await);

    // Retry delay is persisted; the final permitted failure dead-letters the event.
    let retry_id = seed_event(&admin, tenant_id).await;
    let initial = claim(&worker, tenant_id, 1, 2).await;
    let initial = initial
        .into_iter()
        .find(|event| event.0 == retry_id)
        .expect("retry event must be claimed");
    assert!(fail(&worker, tenant_id, retry_id, initial.1, 2).await);

    sqlx::query(
        "UPDATE public.integration_outbox          SET available_at = now() - interval '1 second'          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant_id)
    .bind(retry_id)
    .execute(&admin)
    .await
    .expect("admin must make the disposable retry event available");

    let final_attempt = claim(&worker, tenant_id, 1, 2).await;
    let final_attempt = final_attempt
        .into_iter()
        .find(|event| event.0 == retry_id)
        .expect("retry event must be claimable for its final attempt");
    assert_eq!(final_attempt.2, 2);
    assert!(fail(&worker, tenant_id, retry_id, final_attempt.1, 2).await);

    let dead_lettered: bool = sqlx::query_scalar(
        "SELECT dead_lettered_at IS NOT NULL          FROM public.integration_outbox WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant_id)
    .bind(retry_id)
    .fetch_one(&admin)
    .await
    .expect("admin must inspect the isolated dead-letter fixture");
    assert!(dead_lettered);

    let pending = claim(&worker, tenant_id, 10, 2).await;
    assert!(!pending.iter().any(|event| event.0 == retry_id));

    let _: (i64, i64, i64, f64, i64) = sqlx::query_as(
        "SELECT pending_count, dead_letter_count, expired_lease_count,          oldest_pending_seconds, attempts_total          FROM public.arima_outbox_metrics()",
    )
    .fetch_one(&worker)
    .await
    .expect("dedicated worker role must read aggregate outbox metrics");

    // Remove the disposable fixture so a reused PostgreSQL database starts clean
    // for `scripts/qualification/test-outbox-worker.sh`.
    for statement in [
        "DELETE FROM public.integration_outbox WHERE tenant_id = $1",
        "DELETE FROM public.integration_outbox_tenants WHERE tenant_id = $1",
        "DELETE FROM public.tenants WHERE id = $1",
    ] {
        sqlx::query(statement)
            .bind(tenant_id)
            .execute(&admin)
            .await
            .expect("admin must clean up the disposable outbox tenant fixture");
    }

    worker.close().await;
    admin.close().await;
}

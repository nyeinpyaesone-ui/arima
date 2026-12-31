use std::{env, time::Duration};

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use tokio::{
    signal::unix::{SignalKind, signal},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use tracing::{error, info, warn};
use uuid::Uuid;

#[path = "../logging.rs"]
mod logging;

#[derive(Clone)]
struct HealthState {
    database: PgPool,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "alive" })
}

async fn readiness(State(state): State<HealthState>) -> (StatusCode, Json<HealthResponse>) {
    match tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.database),
    )
    .await
    {
        Ok(Ok(1)) => (StatusCode::OK, Json(HealthResponse { status: "ready" })),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse {
                status: "not_ready",
            }),
        ),
    }
}

fn health_router(database: PgPool) -> Router {
    Router::new()
        .route("/health/live", get(liveness))
        .route("/health/ready", get(readiness))
        .with_state(HealthState { database })
}

#[derive(Clone)]
struct Config {
    database_url: String,
    webhook_url: String,
    webhook_secret: String,
    poll_interval: Duration,
    batch_size: i32,
    lease_seconds: i32,
    max_attempts: i32,
    base_delay_seconds: i32,
    max_delay_seconds: i32,
    max_in_flight: usize,
}

#[derive(Deserialize, Serialize)]
struct DeliveryClaims {
    sub: String,
    tenant_id: String,
    event_id: String,
    event_type: String,
    aggregate_type: String,
    aggregate_id: String,
    payload_sha256: String,
    iat: usize,
    exp: usize,
}

struct Event {
    id: Uuid,
    tenant_id: Uuid,
    event_type: String,
    aggregate_type: String,
    aggregate_id: Uuid,
    payload: Value,
    occurred_at: String,
    attempts: i32,
    lease_token: Uuid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FailureClass {
    Retryable,
    Permanent,
}

fn classify_http_status(status: reqwest::StatusCode) -> FailureClass {
    if status.is_server_error() || matches!(status.as_u16(), 408 | 425 | 429) {
        FailureClass::Retryable
    } else {
        FailureClass::Permanent
    }
}

fn integer(
    name: &str,
    default: i32,
    min: i32,
    max: i32,
) -> Result<i32, Box<dyn std::error::Error>> {
    let value = env::var(name)
        .unwrap_or_else(|_| default.to_string())
        .parse::<i32>()?;
    if !(min..=max).contains(&value) {
        return Err(format!("{name} must be between {min} and {max}").into());
    }
    Ok(value)
}

fn config() -> Result<Config, Box<dyn std::error::Error>> {
    let database_url = env::var("ARIMA_OUTBOX_DATABASE_URL")?;
    let webhook_url = env::var("ARIMA_OUTBOX_WEBHOOK_URL")?;
    let parsed = reqwest::Url::parse(&webhook_url)?;
    let local_http = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
    if parsed.username() != ""
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(
            "ARIMA_OUTBOX_WEBHOOK_URL must not embed credentials, query parameters or fragments"
                .into(),
        );
    }
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local_http) {
        return Err("ARIMA_OUTBOX_WEBHOOK_URL must use HTTPS (HTTP is allowed only for loopback development)".into());
    }
    let webhook_secret = env::var("ARIMA_OUTBOX_WEBHOOK_SECRET")?;
    if webhook_secret.len() < 32 {
        return Err("ARIMA_OUTBOX_WEBHOOK_SECRET must contain at least 32 characters".into());
    }
    let base_delay_seconds = integer("ARIMA_OUTBOX_BASE_DELAY_SECONDS", 2, 1, 300)?;
    let max_delay_seconds = integer("ARIMA_OUTBOX_MAX_DELAY_SECONDS", 900, 2, 86400)?;
    if max_delay_seconds < base_delay_seconds {
        return Err("ARIMA_OUTBOX_MAX_DELAY_SECONDS must be greater than or equal to ARIMA_OUTBOX_BASE_DELAY_SECONDS".into());
    }
    Ok(Config {
        database_url,
        webhook_url,
        webhook_secret,
        poll_interval: Duration::from_millis(integer(
            "ARIMA_OUTBOX_POLL_INTERVAL_MS",
            1000,
            100,
            60000,
        )? as u64),
        batch_size: integer("ARIMA_OUTBOX_BATCH_SIZE", 20, 1, 100)?,
        lease_seconds: integer("ARIMA_OUTBOX_LEASE_SECONDS", 60, 30, 900)?,
        max_attempts: integer("ARIMA_OUTBOX_MAX_ATTEMPTS", 10, 1, 20)?,
        base_delay_seconds,
        max_delay_seconds,
        max_in_flight: integer("ARIMA_OUTBOX_MAX_IN_FLIGHT", 8, 1, 32)? as usize,
    })
}

async fn log_metrics(pool: &PgPool) -> Result<(), sqlx::Error> {
    let row = sqlx::query(
        "SELECT pending_count,dead_letter_count,expired_lease_count,oldest_pending_seconds,attempts_total FROM public.arima_outbox_metrics()"
    )
    .fetch_one(pool)
    .await?;
    info!(
        pending_count = row.get::<i64, _>("pending_count"),
        dead_letter_count = row.get::<i64, _>("dead_letter_count"),
        expired_lease_count = row.get::<i64, _>("expired_lease_count"),
        oldest_pending_seconds = row.get::<f64, _>("oldest_pending_seconds"),
        attempts_total = row.get::<i64, _>("attempts_total"),
        "outbox delivery metrics"
    );
    Ok(())
}

async fn drain_deliveries(deliveries: &mut JoinSet<()>) -> bool {
    let drained = timeout(Duration::from_secs(30), async {
        while let Some(result) = deliveries.join_next().await {
            if let Err(err) = result {
                error!(error = %err, "outbox delivery task failed during shutdown");
            }
        }
    })
    .await
    .is_ok();

    if !drained {
        warn!(
            active_deliveries = deliveries.len(),
            "shutdown drain deadline exceeded; aborting remaining tasks and relying on lease expiry"
        );
        deliveries.abort_all();
        while deliveries.join_next().await.is_some() {}
    }

    drained
}

async fn tenant_ids(pool: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT tenant_id FROM public.arima_outbox_tenant_ids()")
        .fetch_all(pool)
        .await
}

async fn claim(
    pool: &PgPool,
    tenant_id: Uuid,
    config: &Config,
    limit: i32,
) -> Result<Vec<Event>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query(
        "SELECT id,tenant_id,event_type,aggregate_type,aggregate_id,payload,occurred_at,attempts,lease_token FROM public.arima_outbox_claim($1,$2,$3,$4)"
    )
    .bind(tenant_id)
    .bind(limit)
    .bind(config.lease_seconds)
    .bind(config.max_attempts)
    .fetch_all(&mut *tx)
    .await?;
    let events = rows
        .into_iter()
        .map(|row| Event {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            event_type: row.get("event_type"),
            aggregate_type: row.get("aggregate_type"),
            aggregate_id: row.get("aggregate_id"),
            payload: row.get("payload"),
            occurred_at: row.get("occurred_at"),
            attempts: row.get("attempts"),
            lease_token: row.get("lease_token"),
        })
        .collect();
    tx.commit().await?;
    Ok(events)
}

fn available_claim_limit(batch_size: i32, max_in_flight: usize, active: usize) -> i32 {
    batch_size.min(max_in_flight.saturating_sub(active) as i32)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn delivery_token(event: &Event, secret: &str) -> Result<String, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as usize;
    let claims = DeliveryClaims {
        sub: "arima-outbox-worker".to_owned(),
        tenant_id: event.tenant_id.to_string(),
        event_id: event.id.to_string(),
        event_type: event.event_type.clone(),
        aggregate_type: event.aggregate_type.clone(),
        aggregate_id: event.aggregate_id.to_string(),
        payload_sha256: sha256_hex(
            &serde_json::to_vec(&event.payload).map_err(|err| err.to_string())?,
        ),
        iat: now,
        exp: now + 300,
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

async fn acknowledge(pool: &PgPool, event: &Event) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let acknowledged = sqlx::query_scalar::<_, bool>("SELECT public.arima_outbox_ack($1,$2,$3)")
        .bind(event.tenant_id)
        .bind(event.id)
        .bind(event.lease_token)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(acknowledged)
}

async fn record_failure(
    pool: &PgPool,
    event: &Event,
    config: &Config,
    max_attempts: i32,
    reason: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let recorded =
        sqlx::query_scalar::<_, bool>("SELECT public.arima_outbox_fail($1,$2,$3,$4,$5,$6,$7)")
            .bind(event.tenant_id)
            .bind(event.id)
            .bind(event.lease_token)
            .bind(reason)
            .bind(max_attempts)
            .bind(config.base_delay_seconds)
            .bind(config.max_delay_seconds)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    Ok(recorded)
}

async fn deliver(client: &reqwest::Client, pool: &PgPool, event: Event, config: &Config) {
    info!(
        event_id = %event.id,
        event_type = %event.event_type,
        attempt = event.attempts,
        "delivery.started"
    );
    let token = match delivery_token(&event, &config.webhook_secret) {
        Ok(value) => value,
        Err(err) => {
            let reason = format!("could not sign outbox delivery: {err}");
            match record_failure(pool, &event, config, event.attempts, &reason).await {
                Ok(true) => {
                    error!(event_id = %event.id, "could not sign outbox delivery; failure persisted")
                }
                Ok(false) => {
                    warn!(event_id = %event.id, "outbox lease expired before signing failure could be recorded")
                }
                Err(db_err) => {
                    error!(event_id = %event.id, error = %db_err, "could not persist signing failure")
                }
            }
            return;
        }
    };
    let result = client
        .post(&config.webhook_url)
        .header("X-Arima-Event-Id", event.id.to_string())
        .header("X-Arima-Delivery-Token", token)
        .header("Idempotency-Key", event.id.to_string())
        .json(&json!({
            "id": event.id,
            "tenant_id": event.tenant_id,
            "event_type": event.event_type,
            "aggregate_type": event.aggregate_type,
            "aggregate_id": event.aggregate_id,
            "occurred_at": event.occurred_at,
            "attempt": event.attempts,
            "payload": event.payload
        }))
        .send()
        .await;

    let (failure, failure_class) = match result {
        Ok(response) if response.status().is_success() => match acknowledge(pool, &event).await {
            Ok(true) => {
                info!(
                    event_id = %event.id,
                    attempt = event.attempts,
                    "delivery.acknowledged"
                );
                return;
            }
            Ok(false) => {
                warn!(
                    event_id = %event.id,
                    attempt = event.attempts,
                    "delivery.lease_lost"
                );
                return;
            }
            Err(err) => {
                error!(
                    event_id = %event.id,
                    error = %err,
                    "delivery accepted by receiver but acknowledgement failed; receiver must deduplicate event id"
                );
                return;
            }
        },
        Ok(response) => {
            let status = response.status();
            (
                format!("webhook returned HTTP {status}"),
                classify_http_status(status),
            )
        }
        Err(err) => (
            format!(
                "webhook transport failure (timeout={}, connect={})",
                err.is_timeout(),
                err.is_connect()
            ),
            FailureClass::Retryable,
        ),
    };

    let max_attempts = match failure_class {
        FailureClass::Retryable => config.max_attempts,
        FailureClass::Permanent => event.attempts,
    };
    match record_failure(pool, &event, config, max_attempts, &failure).await {
        Ok(true)
            if failure_class == FailureClass::Permanent
                || event.attempts >= config.max_attempts =>
        {
            warn!(
                event_id = %event.id,
                attempt = event.attempts,
                result_class = "permanent",
                reason = %failure,
                "delivery.dead_lettered"
            )
        }
        Ok(true) => {
            warn!(
                event_id = %event.id,
                attempt = event.attempts,
                result_class = "transient",
                reason = %failure,
                "delivery.retry_scheduled"
            )
        }
        Ok(false) => {
            warn!(
                event_id = %event.id,
                attempt = event.attempts,
                "delivery.lease_lost"
            )
        }
        Err(err) => {
            error!(
                event_id = %event.id,
                error = %err,
                "delivery.failure_persist_failed"
            )
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    logging::init("arima-outbox-worker");

    let config = config()?;
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("arima-outbox-worker/", env!("CARGO_PKG_VERSION")))
        .build()?;

    let health_port = env::var("ARIMA_OUTBOX_HEALTH_PORT")
        .unwrap_or_else(|_| "10001".to_owned())
        .parse::<u16>()?;
    let health_listener = tokio::net::TcpListener::bind(("0.0.0.0", health_port)).await?;
    let health_database = pool.clone();
    tokio::spawn(async move {
        if let Err(err) = axum::serve(health_listener, health_router(health_database)).await {
            error!(error = %err, "outbox worker health server stopped");
        }
    });

    info!(health_port, "outbox worker health endpoints listening");

    info!(
        event = "worker.started",
        "ARIMA PostgreSQL outbox worker started"
    );
    let mut terminate = signal(SignalKind::terminate())?;
    let mut shutdown = Box::pin(async {
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    });
    let mut next_metrics = Instant::now();
    let mut poll_cycle: u64 = 0;
    loop {
        poll_cycle = poll_cycle.saturating_add(1);
        let cycle_id = poll_cycle;
        info!(
            cycle_id,
            event = "worker.poll.started",
            "outbox poll cycle started"
        );
        if Instant::now() >= next_metrics {
            let metrics_result = tokio::select! {
                signal = &mut shutdown => {
                    if let Err(err) = signal {
                        warn!(error = %err, "worker shutdown signal handler failed");
                    }
                    info!(event = "worker.shutdown.completed", "worker shutdown completed before metrics query");
                    return Ok(());
                }
                result = log_metrics(&pool) => result,
            };
            if let Err(err) = metrics_result {
                error!(error = %err, "could not read outbox delivery metrics");
            }
            next_metrics = Instant::now() + Duration::from_secs(60);
        }
        let tenants_result = tokio::select! {
            signal = &mut shutdown => {
                if let Err(err) = signal {
                    warn!(error = %err, "worker shutdown signal handler failed");
                }
                info!(event = "worker.shutdown.completed", "worker shutdown completed before tenant scan");
                return Ok(());
            }
            result = tenant_ids(&pool) => result,
        };
        match tenants_result {
            Ok(tenants) => {
                info!(
                    cycle_id,
                    tenant_count = tenants.len(),
                    event = "worker.tenants.loaded",
                    "tenant scan loaded"
                );
                let mut processed = 0usize;
                let mut deliveries = JoinSet::new();
                let mut next_tenant_index = 0usize;
                loop {
                    let mut claimed_any = false;

                    // Rotate the starting tenant on every refill cycle so one
                    // busy tenant cannot monopolize all delivery capacity.
                    for offset in 0..tenants.len() {
                        let available = config.max_in_flight.saturating_sub(deliveries.len());
                        if available == 0 {
                            break;
                        }

                        let tenant_index = (next_tenant_index + offset) % tenants.len();
                        let tenant_id = tenants[tenant_index];
                        let claim_limit = available_claim_limit(
                            config.batch_size,
                            config.max_in_flight,
                            deliveries.len(),
                        );
                        info!(
                            cycle_id,
                            tenant_id = %tenant_id,
                            claim_limit,
                            event = "tenant.claim.started",
                            "claiming due outbox events"
                        );
                        let claim_result = tokio::select! {
                            signal = &mut shutdown => {
                                if let Err(err) = signal {
                                    warn!(error = %err, "worker shutdown signal handler failed");
                                }
                                warn!(
                                    active_deliveries = deliveries.len(),
                                    event = "worker.shutdown.started",
                                    "shutdown requested during outbox claim; stopping claims and draining deliveries"
                                );
                                let drained = drain_deliveries(&mut deliveries).await;
                                info!(
                                    drained,
                                    event = "worker.shutdown.completed",
                                    "outbox worker shutdown completed"
                                );
                                return Ok(());
                            }
                            result = claim(&pool, tenant_id, &config, claim_limit) => result,
                        };
                        match claim_result {
                            Ok(events) => {
                                info!(
                                    cycle_id,
                                    tenant_id = %tenant_id,
                                    claimed_count = events.len(),
                                    event = "tenant.claim.completed",
                                    "outbox claim completed"
                                );
                                if !events.is_empty() {
                                    claimed_any = true;
                                    processed += events.len();
                                }
                                for event in events {
                                    let client = client.clone();
                                    let pool = pool.clone();
                                    let config = config.clone();
                                    deliveries.spawn(async move {
                                        deliver(&client, &pool, event, &config).await;
                                    });
                                }
                            }
                            Err(err) => {
                                error!(tenant_id = %tenant_id, error = %err, "outbox claim failed");
                            }
                        }
                    }

                    if !tenants.is_empty() {
                        next_tenant_index = (next_tenant_index + 1) % tenants.len();
                    }

                    if deliveries.is_empty() && !claimed_any {
                        // No active deliveries and no tenant has another claimable event.
                        info!(cycle_id, event = "worker.idle", "outbox queue is idle");
                        break;
                    }

                    tokio::select! {
                        signal = &mut shutdown => {
                            if let Err(err) = signal {
                                warn!(error = %err, "worker shutdown signal handler failed");
                            }
                            warn!(
                                active_deliveries = deliveries.len(),
                                event = "worker.shutdown.started",
                                "shutdown requested; stopping claims and draining in-flight deliveries"
                            );
                            let drained = drain_deliveries(&mut deliveries).await;
                            info!(
                                drained,
                                event = "worker.shutdown.completed",
                                "outbox worker shutdown completed"
                            );
                            return Ok(());
                        }
                        result = deliveries.join_next(), if !deliveries.is_empty() => {
                            if let Some(Err(err)) = result {
                                error!(error = %err, "outbox delivery task failed");
                            }
                        }
                    }
                }
                if processed == 0 {
                    tokio::select! {
                        signal = &mut shutdown => {
                            if let Err(err) = signal {
                                warn!(error = %err, "worker shutdown signal handler failed");
                            }
                            info!(event = "worker.shutdown.completed", "idle worker shutdown completed");
                            return Ok(());
                        }
                        _ = sleep(config.poll_interval) => {}
                    }
                }
            }
            Err(err) => {
                error!(error = %err, "could not enumerate outbox tenants");
                tokio::select! {
                    signal = &mut shutdown => {
                        if let Err(signal_err) = signal {
                            warn!(error = %signal_err, "worker shutdown signal handler failed");
                        }
                        info!(event = "worker.shutdown.completed", "worker shutdown completed after tenant scan failure");
                        return Ok(());
                    }
                    _ = sleep(config.poll_interval) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{DecodingKey, Validation, decode};

    #[tokio::test]
    async fn worker_liveness_endpoint_reports_alive() {
        assert_eq!(liveness().await.0.status, "alive");
    }

    #[test]
    fn claim_limit_never_exceeds_available_delivery_slots() {
        assert_eq!(available_claim_limit(100, 8, 0), 8);
        assert_eq!(available_claim_limit(100, 8, 7), 1);
        assert_eq!(available_claim_limit(20, 8, 8), 0);
        assert_eq!(available_claim_limit(3, 8, 0), 3);
    }

    #[test]
    fn transient_http_failures_retry_but_permanent_client_errors_dead_letter() {
        for status in [
            reqwest::StatusCode::REQUEST_TIMEOUT,
            reqwest::StatusCode::TOO_EARLY,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            reqwest::StatusCode::BAD_GATEWAY,
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            reqwest::StatusCode::GATEWAY_TIMEOUT,
        ] {
            assert_eq!(classify_http_status(status), FailureClass::Retryable);
        }

        for status in [
            reqwest::StatusCode::BAD_REQUEST,
            reqwest::StatusCode::UNAUTHORIZED,
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::NOT_FOUND,
            reqwest::StatusCode::UNPROCESSABLE_ENTITY,
            reqwest::StatusCode::PERMANENT_REDIRECT,
        ] {
            assert_eq!(classify_http_status(status), FailureClass::Permanent);
        }
    }

    #[test]
    fn delivery_token_is_signed_and_contains_stable_event_identity() {
        let event = Event {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            event_type: "inventory.stock.received".to_owned(),
            aggregate_type: "goods_receipt".to_owned(),
            aggregate_id: Uuid::new_v4(),
            payload: json!({"receipt_number":"GR-1001"}),
            occurred_at: "2026-12-06T00:00:00Z".to_owned(),
            attempts: 1,
            lease_token: Uuid::new_v4(),
        };
        let secret = "qualification-webhook-secret-with-more-than-32-bytes";
        let token = delivery_token(&event, secret).expect("token must be signed");
        let claims = decode::<DeliveryClaims>(
            &token,
            &DecodingKey::from_secret(secret.as_bytes()).expect("valid test secret"),
            &Validation::new(Algorithm::HS256),
        );
        assert!(claims.is_ok());
        let claims = claims.unwrap().claims;
        assert_eq!(claims.event_id, event.id.to_string());
        assert_eq!(claims.tenant_id, event.tenant_id.to_string());
        assert_eq!(claims.event_type, event.event_type);
        assert_eq!(
            claims.payload_sha256,
            sha256_hex(&serde_json::to_vec(&event.payload).unwrap())
        );
    }

    #[test]
    fn signed_delivery_token_preserves_legacy_event_type() {
        let event = Event {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            event_type: "people.employee.created".to_owned(),
            aggregate_type: "employee".to_owned(),
            aggregate_id: Uuid::new_v4(),
            payload: json!({"employee_number":"E-1001"}),
            occurred_at: "2026-12-30T00:00:00Z".to_owned(),
            attempts: 1,
            lease_token: Uuid::new_v4(),
        };
        let secret = "qualification-webhook-secret-with-more-than-32-bytes";
        let token = delivery_token(&event, secret).expect("token must be signed");
        let claims = decode::<DeliveryClaims>(
            &token,
            &DecodingKey::from_secret(secret.as_bytes()).expect("valid test secret"),
            &Validation::new(Algorithm::HS256),
        )
        .expect("token must decode");
        assert_eq!(claims.claims.event_type, "people.employee.created");
    }
}

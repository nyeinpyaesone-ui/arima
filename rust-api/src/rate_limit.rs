//! Fail-open, Redis-backed API rate limiting for `/api/v1` business routes
//! (`ERP-XD-013`).
//!
//! Disabled unless `ARIMA_REDIS_URL` is configured. Redis is optional and
//! non-authoritative (docs/software/operations/redis-best-practices.md): every
//! Redis error, timeout, or invalid configuration degrades to "allow", so
//! business correctness never depends on Redis availability. Keys follow the
//! documented namespace
//! `arima:<env>:v1:tenant:<tenant-uuid>:ratelimit:<class>:<scope>` and the
//! tenant/subject come only from verified OIDC claims (`auth::verified_claims`),
//! never from raw request input.

use std::{
    env,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};
use redis::Script;
use uuid::Uuid;

use crate::{AppState, auth, contract, domain};

const DEFAULT_ENV_SEGMENT: &str = "dev";
const DEFAULT_READ_PER_MIN: u32 = 600;
const DEFAULT_WRITE_PER_MIN: u32 = 120;
const MAX_ENV_SEGMENT_LEN: usize = 32;
const MAX_SCOPE_LEN: usize = 64;
/// Bounded wall-clock budget for one rate-limit consume, including the Redis
/// call; exceeding it fails open.
const CONSUME_TIMEOUT: Duration = Duration::from_millis(150);
/// Connection-level response timeout for Redis operations.
const REDIS_RESPONSE_TIMEOUT: Duration = Duration::from_millis(100);
/// Connection-level connect timeout for Redis operations.
const REDIS_CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);

const RATE_LIMIT_HEADER_LIMIT: HeaderName = HeaderName::from_static("ratelimit-limit");
const RATE_LIMIT_HEADER_REMAINING: HeaderName = HeaderName::from_static("ratelimit-remaining");
const RATE_LIMIT_HEADER_RESET: HeaderName = HeaderName::from_static("ratelimit-reset");

/// Token bucket: one hash per bucket key with named `tokens`/`ts` fields.
/// KEYS[1] = bucket key; ARGV = capacity, refill_per_sec, now_ms, ttl_ms.
/// Returns {allowed, retry_after_seconds, remaining_tokens, reset_seconds};
/// reset_seconds is the time until the bucket is fully refilled.
const TOKEN_BUCKET_LUA: &str = r#"
local capacity = tonumber(ARGV[1])
local refill_per_sec = tonumber(ARGV[2])
local now_ms = tonumber(ARGV[3])
local ttl_ms = tonumber(ARGV[4])
local state = redis.call('HMGET', KEYS[1], 'tokens', 'ts')
local tokens = tonumber(state[1])
local ts = tonumber(state[2])
if tokens == nil or ts == nil then
  tokens = capacity
  ts = now_ms
end
local elapsed = math.max(0, now_ms - ts) / 1000.0
tokens = math.min(capacity, tokens + elapsed * refill_per_sec)
local allowed = 0
local retry_after = 0
if tokens >= 1 then
  allowed = 1
  tokens = tokens - 1
else
  retry_after = math.ceil((1 - tokens) / refill_per_sec)
end
redis.call('HSET', KEYS[1], 'tokens', tokens, 'ts', now_ms)
-- ~10% TTL jitter (docs/software/operations/redis-best-practices.md) so
-- bucket keys do not all expire together.
local jittered_ttl = math.floor(ttl_ms * (0.9 + 0.2 * math.random()))
redis.call('PEXPIRE', KEYS[1], jittered_ttl)
-- Seconds until the bucket is fully refilled from the post-consume tokens.
local reset_seconds = math.ceil((capacity - tokens) / refill_per_sec)
return { allowed, retry_after, math.floor(tokens), reset_seconds }
"#;

/// Safe methods are reads; every other method is a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteClass {
    Read,
    Write,
}

impl RouteClass {
    pub(crate) fn from_method(method: &Method) -> Self {
        if matches!(*method, Method::GET | Method::HEAD) {
            Self::Read
        } else {
            Self::Write
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

/// Parsed rate-limiter configuration. Any present-but-invalid variable makes
/// setup fail so the caller can disable the limiter instead of enforcing
/// unintended limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RateLimitConfig {
    pub(crate) env_segment: String,
    pub(crate) read_per_min: u32,
    pub(crate) write_per_min: u32,
}

impl RateLimitConfig {
    /// Parse raw environment values; unset/empty variables fall back to the
    /// documented defaults. `Err(variable)` names the invalid variable.
    pub(crate) fn from_values(
        env_segment: Option<&str>,
        read_per_min: Option<&str>,
        write_per_min: Option<&str>,
    ) -> Result<Self, &'static str> {
        let env_segment = match env_segment.map(str::trim).filter(|value| !value.is_empty()) {
            None => DEFAULT_ENV_SEGMENT.to_owned(),
            Some(value) => {
                let valid = value.len() <= MAX_ENV_SEGMENT_LEN
                    && value.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    });
                if !valid {
                    return Err("ARIMA_ENV");
                }
                value.to_owned()
            }
        };
        let read_per_min = parse_per_min(
            read_per_min,
            "ARIMA_RATELIMIT_READ_PER_MIN",
            DEFAULT_READ_PER_MIN,
        )?;
        let write_per_min = parse_per_min(
            write_per_min,
            "ARIMA_RATELIMIT_WRITE_PER_MIN",
            DEFAULT_WRITE_PER_MIN,
        )?;
        Ok(Self {
            env_segment,
            read_per_min,
            write_per_min,
        })
    }
}

fn parse_per_min(
    value: Option<&str>,
    name: &'static str,
    default: u32,
) -> Result<u32, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(default),
        Some(value) => value
            .parse::<u32>()
            .map_err(|_| name)
            .and_then(|parsed| if parsed == 0 { Err(name) } else { Ok(parsed) }),
    }
}

#[derive(Debug)]
pub(crate) enum RateLimiterSetupError {
    /// `ARIMA_ENV` or a per-minute limit variable is present but invalid.
    InvalidConfig(&'static str),
    /// `ARIMA_REDIS_URL` is not a parseable Redis URL.
    InvalidUrl,
    /// The initial Redis connection could not be established.
    Connect,
}

impl std::fmt::Display for RateLimiterSetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig(variable) => write!(f, "invalid {variable}"),
            Self::InvalidUrl => write!(f, "ARIMA_REDIS_URL is not a valid Redis URL"),
            Self::Connect => write!(f, "initial Redis connection failed"),
        }
    }
}

/// Token bucket parameters. `refill_per_sec` is a scheduling rate, not a
/// financial quantity; the bucket state lives in Redis as a float.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BucketSpec {
    /// Token capacity; equals the per-minute budget (burst = capacity).
    pub(crate) capacity: u32,
    /// Tokens added per second (`capacity / 60`).
    pub(crate) refill_per_sec: f64,
}

impl BucketSpec {
    pub(crate) fn per_minute(capacity: u32) -> Self {
        Self {
            capacity,
            refill_per_sec: capacity as f64 / 60.0,
        }
    }

    /// Idle-key TTL in milliseconds: time to refill from empty plus one second
    /// of slack, so every bucket key is bounded. The Lua script applies
    /// roughly 10% jitter to this base (redis-best-practices policy).
    pub(crate) fn ttl_ms(&self) -> i64 {
        (self.capacity as f64 / self.refill_per_sec * 1000.0).ceil() as i64 + 1_000
    }
}

/// Raw result of one bucket consume: `allowed` plus the values needed for
/// `Retry-After` and the `RateLimit-*` headers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RawOutcome {
    pub(crate) allowed: bool,
    pub(crate) retry_after_seconds: u32,
    pub(crate) remaining: u32,
    pub(crate) reset_seconds: u32,
}

#[derive(Debug)]
pub(crate) enum BackendError {
    /// The Redis call failed (connection, protocol, or script error).
    Redis,
}

pub(crate) trait RateLimitBackend: Send + Sync {
    fn consume<'a>(
        &'a self,
        key: &'a str,
        spec: BucketSpec,
    ) -> Pin<Box<dyn Future<Output = Result<RawOutcome, BackendError>> + Send + 'a>>;
}

#[derive(Clone, Debug)]
pub(crate) struct RedisRateLimitBackend {
    pub(crate) manager: redis::aio::ConnectionManager,
    script: Script,
}

impl RedisRateLimitBackend {
    /// Connect eagerly so startup failures surface as a setup error the caller
    /// logs while disabling the limiter (fail-open for requests).
    pub(crate) async fn connect(url: &str) -> Result<Self, RateLimiterSetupError> {
        let client = redis::Client::open(url).map_err(|_| RateLimiterSetupError::InvalidUrl)?;
        let config = redis::aio::ConnectionManagerConfig::new()
            .set_response_timeout(Some(REDIS_RESPONSE_TIMEOUT))
            .set_connection_timeout(Some(REDIS_CONNECTION_TIMEOUT))
            // The consume script mutates bucket state, so connection-level
            // retries must not replay it (redis-best-practices: retry only
            // idempotent operations).
            .set_number_of_retries(0)
            .set_min_delay(Duration::from_millis(50))
            .set_max_delay(Duration::from_secs(2));
        let manager = redis::aio::ConnectionManager::new_with_config(client, config)
            .await
            .map_err(|_| RateLimiterSetupError::Connect)?;
        Ok(Self {
            manager,
            script: Script::new(TOKEN_BUCKET_LUA),
        })
    }
}

impl RateLimitBackend for RedisRateLimitBackend {
    fn consume<'a>(
        &'a self,
        key: &'a str,
        spec: BucketSpec,
    ) -> Pin<Box<dyn Future<Output = Result<RawOutcome, BackendError>> + Send + 'a>> {
        Box::pin(async move {
            let mut connection = self.manager.clone();
            let now_ms: i64 = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| BackendError::Redis)?
                .as_millis()
                .try_into()
                .map_err(|_| BackendError::Redis)?;
            // Script::invoke handles SCRIPT LOAD plus the NOSCRIPT retry.
            let outcome: (i64, i64, i64, i64) = self
                .script
                .key(key)
                .arg(spec.capacity)
                .arg(spec.refill_per_sec)
                .arg(now_ms)
                .arg(spec.ttl_ms())
                .invoke_async(&mut connection)
                .await
                .map_err(|error| {
                    // Log the error kind only: Redis error strings can embed
                    // the connection URL, which may carry credentials.
                    tracing::warn!(kind = ?error.kind(), "redis rate-limit consume failed");
                    BackendError::Redis
                })?;
            Ok(RawOutcome {
                allowed: outcome.0 == 1,
                retry_after_seconds: outcome.1.max(0) as u32,
                remaining: outcome.2.max(0) as u32,
                reset_seconds: outcome.3.max(0) as u32,
            })
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Allowed {
        limit: u32,
        remaining: u32,
        reset_seconds: u32,
    },
    Denied {
        retry_after_seconds: u32,
        limit: u32,
        remaining: u32,
        reset_seconds: u32,
    },
    /// Redis was unavailable or too slow; the request is allowed without
    /// limit headers.
    FailOpen,
}

#[derive(Clone)]
pub(crate) struct RateLimiter {
    config: RateLimitConfig,
    backend: Arc<dyn RateLimitBackend>,
}

impl RateLimiter {
    /// Build the limiter from the environment. `Ok(None)` means rate limiting
    /// is disabled (`ARIMA_REDIS_URL` unset). `Err` means Redis was requested
    /// but configuration or the initial connection failed; the caller must
    /// disable the limiter and keep serving (fail-open).
    pub(crate) async fn from_env() -> Result<Option<Self>, RateLimiterSetupError> {
        let url = env::var("ARIMA_REDIS_URL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let Some(url) = url else {
            return Ok(None);
        };
        let config = RateLimitConfig::from_values(
            env::var("ARIMA_ENV").ok().as_deref(),
            env::var("ARIMA_RATELIMIT_READ_PER_MIN").ok().as_deref(),
            env::var("ARIMA_RATELIMIT_WRITE_PER_MIN").ok().as_deref(),
        )
        .map_err(RateLimiterSetupError::InvalidConfig)?;
        let backend = RedisRateLimitBackend::connect(&url).await?;
        Ok(Some(Self {
            config,
            backend: Arc::new(backend),
        }))
    }

    pub(crate) async fn check(
        &self,
        tenant_id: Uuid,
        subject: &str,
        class: RouteClass,
    ) -> Decision {
        let key = rate_limit_key(&self.config, tenant_id, subject, class);
        let spec = match class {
            RouteClass::Read => BucketSpec::per_minute(self.config.read_per_min),
            RouteClass::Write => BucketSpec::per_minute(self.config.write_per_min),
        };
        match tokio::time::timeout(CONSUME_TIMEOUT, self.backend.consume(&key, spec)).await {
            Err(_elapsed) => Decision::FailOpen,
            Ok(Err(_)) => Decision::FailOpen,
            Ok(Ok(raw)) => {
                if raw.allowed {
                    Decision::Allowed {
                        limit: spec.capacity,
                        remaining: raw.remaining,
                        reset_seconds: raw.reset_seconds,
                    }
                } else {
                    Decision::Denied {
                        retry_after_seconds: raw.retry_after_seconds.max(1),
                        limit: spec.capacity,
                        remaining: raw.remaining,
                        reset_seconds: raw.reset_seconds,
                    }
                }
            }
        }
    }
}

/// Documented key namespace:
/// `arima:<env>:v1:tenant:<tenant-uuid>:ratelimit:<class>:<scope>`.
pub(crate) fn rate_limit_key(
    config: &RateLimitConfig,
    tenant_id: Uuid,
    subject: &str,
    class: RouteClass,
) -> String {
    format!(
        "arima:{}:v1:tenant:{}:ratelimit:{}:{}",
        config.env_segment,
        tenant_id,
        class.as_str(),
        scope_segment(subject)
    )
}

fn scope_segment(subject: &str) -> String {
    let trimmed = subject.trim();
    // ':' is deliberately excluded so the key always splits into exactly
    // seven namespace segments; anything else falls back to a digest.
    let safe = !trimmed.is_empty()
        && trimmed.len() <= MAX_SCOPE_LEN
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if safe {
        trimmed.to_owned()
    } else {
        // Zero-padded SHA-256 hex digest (repository convention) keeps the key
        // bounded and free of arbitrary claim content.
        domain::sha256_hex(trimmed.as_bytes())
    }
}

/// Apply rate limiting to authenticated `/api/v1` business requests. Layers
/// inside the observability layer, so `x-request-id` correlation and error
/// envelope normalization still apply to 429 responses.
pub(crate) async fn rate_limit_layer(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(limiter) = state.rate_limiter.as_ref() else {
        return next.run(request).await;
    };
    let Some(token) = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        // No usable bearer token: let the handler return the canonical 401/503.
        return next.run(request).await;
    };
    let (subject, tenant_id) = match auth::verified_claims(token).await {
        Ok(identity) => identity,
        Err(_) => return next.run(request).await,
    };
    let class = RouteClass::from_method(request.method());
    match limiter.check(tenant_id, &subject, class).await {
        Decision::FailOpen => {
            state.metrics.record_rate_limit("error");
            next.run(request).await
        }
        Decision::Denied {
            retry_after_seconds,
            limit,
            remaining,
            reset_seconds,
        } => {
            state.metrics.record_rate_limit("denied");
            let mut response = contract::error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "request rate limit exceeded",
            );
            let headers = response.headers_mut();
            insert_u64_header(
                headers,
                header::RETRY_AFTER,
                u64::from(retry_after_seconds.max(1)),
            );
            insert_rate_limit_headers(headers, limit, remaining, reset_seconds);
            response
        }
        Decision::Allowed {
            limit,
            remaining,
            reset_seconds,
        } => {
            state.metrics.record_rate_limit("allowed");
            let mut response = next.run(request).await;
            insert_rate_limit_headers(response.headers_mut(), limit, remaining, reset_seconds);
            response
        }
    }
}

fn insert_rate_limit_headers(
    headers: &mut HeaderMap,
    limit: u32,
    remaining: u32,
    reset_seconds: u32,
) {
    insert_u64_header(headers, RATE_LIMIT_HEADER_LIMIT, u64::from(limit));
    insert_u64_header(headers, RATE_LIMIT_HEADER_REMAINING, u64::from(remaining));
    insert_u64_header(headers, RATE_LIMIT_HEADER_RESET, u64::from(reset_seconds));
}

fn insert_u64_header(headers: &mut HeaderMap, name: HeaderName, value: u64) {
    if let Ok(value) = HeaderValue::from_str(&value.to_string()) {
        headers.insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, middleware, routing::get};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt;

    fn test_config() -> RateLimitConfig {
        RateLimitConfig {
            env_segment: "test".to_owned(),
            read_per_min: 600,
            write_per_min: 120,
        }
    }

    fn test_app(state: AppState) -> Router {
        // A fallback (not `.route(...)`) keeps test scaffolding out of the
        // OpenAPI coverage scan, which matches every route literal in src/.
        Router::new()
            .fallback(get(|| async { StatusCode::OK }))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                rate_limit_layer,
            ))
            .with_state(state)
    }

    #[derive(Clone)]
    struct FakeBackend {
        behavior: FakeBehavior,
        calls: Arc<AtomicUsize>,
    }

    #[derive(Clone, Copy)]
    enum FakeBehavior {
        Allow { remaining: u32 },
        Deny { retry_after_seconds: u32 },
        Fail,
        Hang,
    }

    impl FakeBackend {
        fn new(behavior: FakeBehavior) -> Self {
            Self {
                behavior,
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl RateLimitBackend for FakeBackend {
        fn consume<'a>(
            &'a self,
            _key: &'a str,
            _spec: BucketSpec,
        ) -> Pin<Box<dyn Future<Output = Result<RawOutcome, BackendError>> + Send + 'a>> {
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                match self.behavior {
                    FakeBehavior::Allow { remaining } => Ok(RawOutcome {
                        allowed: true,
                        retry_after_seconds: 0,
                        remaining,
                        reset_seconds: 60,
                    }),
                    FakeBehavior::Deny {
                        retry_after_seconds,
                    } => Ok(RawOutcome {
                        allowed: false,
                        retry_after_seconds,
                        remaining: 0,
                        reset_seconds: 60,
                    }),
                    FakeBehavior::Fail => Err(BackendError::Redis),
                    FakeBehavior::Hang => {
                        // Sleep past the consume timeout; the outer
                        // tokio timeout cancels this future, so the limiter
                        // must fail open for the request.
                        tokio::time::sleep(Duration::from_millis(2_000)).await;
                        Ok(RawOutcome {
                            allowed: true,
                            retry_after_seconds: 0,
                            remaining: 0,
                            reset_seconds: 0,
                        })
                    }
                }
            })
        }
    }

    fn state_with(backend: FakeBackend) -> AppState {
        AppState {
            rate_limiter: Some(Arc::new(RateLimiter {
                config: test_config(),
                backend: Arc::new(backend),
            })),
            ..AppState::default()
        }
    }

    #[test]
    fn route_class_maps_safe_methods_to_reads() {
        assert_eq!(RouteClass::from_method(&Method::GET), RouteClass::Read);
        assert_eq!(RouteClass::from_method(&Method::HEAD), RouteClass::Read);
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(RouteClass::from_method(&method), RouteClass::Write);
        }
        assert_eq!(RouteClass::Read.as_str(), "read");
        assert_eq!(RouteClass::Write.as_str(), "write");
    }

    #[test]
    fn rate_limit_key_follows_the_documented_namespace() {
        let config = test_config();
        let tenant = Uuid::parse_str("20000000-0000-4000-8000-000000000001").unwrap();
        assert_eq!(
            rate_limit_key(&config, tenant, "user-1", RouteClass::Read),
            "arima:test:v1:tenant:20000000-0000-4000-8000-000000000001:ratelimit:read:user-1"
        );
        assert_eq!(
            rate_limit_key(&config, tenant, "user-1", RouteClass::Write),
            "arima:test:v1:tenant:20000000-0000-4000-8000-000000000001:ratelimit:write:user-1"
        );
    }

    #[test]
    fn unsafe_subjects_fall_back_to_a_zero_padded_sha256_segment() {
        let config = test_config();
        let tenant = Uuid::new_v4();
        for subject in [
            "",
            "user 1",
            "user\n1",
            &"u".repeat(MAX_SCOPE_LEN + 1),
            "user:1:2:3:4:5:6:7:8:9:0:a:b:c:d:e:f:g:h:i:j:k:l:m:n",
        ] {
            let key = rate_limit_key(&config, tenant, subject, RouteClass::Read);
            let segments: Vec<&str> = key.split(':').collect();
            assert_eq!(segments.len(), 8, "segment count must stay stable");
            let scope = segments[7];
            assert_eq!(scope.len(), 64);
            assert!(scope.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
        // The digest matches the repository zero-padded SHA-256 convention.
        let key = rate_limit_key(&config, tenant, "user 1", RouteClass::Read);
        let scope = key.rsplit(':').next().unwrap();
        assert_eq!(scope, domain::sha256_hex(b"user 1"));
    }

    #[test]
    fn config_applies_defaults_and_overrides() {
        let config = RateLimitConfig::from_values(None, None, None).unwrap();
        assert_eq!(config.env_segment, "dev");
        assert_eq!(config.read_per_min, DEFAULT_READ_PER_MIN);
        assert_eq!(config.write_per_min, DEFAULT_WRITE_PER_MIN);

        let config =
            RateLimitConfig::from_values(Some("staging"), Some("300"), Some("60")).unwrap();
        assert_eq!(config.env_segment, "staging");
        assert_eq!(config.read_per_min, 300);
        assert_eq!(config.write_per_min, 60);
    }

    #[test]
    fn config_rejects_invalid_values_by_naming_the_variable() {
        assert_eq!(
            RateLimitConfig::from_values(Some("Bad Env"), None, None),
            Err("ARIMA_ENV")
        );
        assert_eq!(
            RateLimitConfig::from_values(Some(&"x".repeat(MAX_ENV_SEGMENT_LEN + 1)), None, None),
            Err("ARIMA_ENV")
        );
        assert_eq!(
            RateLimitConfig::from_values(None, Some("0"), None),
            Err("ARIMA_RATELIMIT_READ_PER_MIN")
        );
        assert_eq!(
            RateLimitConfig::from_values(None, None, Some("abc")),
            Err("ARIMA_RATELIMIT_WRITE_PER_MIN")
        );
    }

    #[test]
    fn bucket_ttl_is_bounded() {
        let spec = BucketSpec::per_minute(600);
        assert_eq!(spec.ttl_ms(), 61_000);
    }

    #[tokio::test]
    async fn redis_connect_failure_is_reported_as_a_setup_error() {
        // Port 1 on loopback refuses connections; startup must surface a setup
        // error so the caller disables the limiter instead of failing requests.
        let error = RedisRateLimitBackend::connect("redis://127.0.0.1:1")
            .await
            .expect_err("refused loopback connect must fail");
        assert!(matches!(error, RateLimiterSetupError::Connect));
    }

    #[tokio::test]
    async fn disabled_limiter_passes_through_without_headers() {
        let response = test_app(AppState::default())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/probe")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get(RATE_LIMIT_HEADER_LIMIT).is_none());
    }

    #[tokio::test]
    async fn allowed_request_carries_limit_headers() {
        let _lock = auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (token, issuer, _server) =
            auth::signed_test_oidc_token(Uuid::new_v4(), "user-allowed").await;
        auth::test_select_issuer(&issuer).await;
        let backend = FakeBackend::new(FakeBehavior::Allow { remaining: 42 });
        let state = state_with(backend.clone());
        let response = test_app(state)
            .oneshot(
                Request::builder()
                    .uri("/api/v1/probe")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(RATE_LIMIT_HEADER_LIMIT).unwrap(),
            "600"
        );
        assert_eq!(
            response.headers().get(RATE_LIMIT_HEADER_REMAINING).unwrap(),
            "42"
        );
        assert_eq!(
            response.headers().get(RATE_LIMIT_HEADER_RESET).unwrap(),
            "60"
        );
        assert!(response.headers().get(header::RETRY_AFTER).is_none());
        assert_eq!(backend.calls(), 1);
    }

    #[tokio::test]
    async fn denied_request_returns_the_rate_limited_envelope() {
        let _lock = auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (token, issuer, _server) =
            auth::signed_test_oidc_token(Uuid::new_v4(), "user-denied").await;
        auth::test_select_issuer(&issuer).await;
        let state = state_with(FakeBackend::new(FakeBehavior::Deny {
            retry_after_seconds: 30,
        }));
        let response = test_app(state)
            .oneshot(
                Request::builder()
                    .uri("/api/v1/probe")
                    .method("POST")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers().get(header::RETRY_AFTER).unwrap(), "30");
        assert_eq!(
            response.headers().get(RATE_LIMIT_HEADER_REMAINING).unwrap(),
            "0"
        );
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], 429);
        assert_eq!(json["code"], "RATE_LIMITED");
        assert_eq!(json["title"], "Too many requests");
    }

    #[tokio::test]
    async fn backend_failure_fails_open_without_headers() {
        let _lock = auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (token, issuer, _server) =
            auth::signed_test_oidc_token(Uuid::new_v4(), "user-failopen").await;
        auth::test_select_issuer(&issuer).await;
        let state = state_with(FakeBackend::new(FakeBehavior::Fail));
        let metrics = state.metrics.clone();
        let response = test_app(state)
            .oneshot(
                Request::builder()
                    .uri("/api/v1/probe")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get(RATE_LIMIT_HEADER_LIMIT).is_none());
        assert!(
            metrics
                .render(false, None)
                .contains("arima_rate_limit_total{outcome=\"error\"} 1")
        );
    }

    #[tokio::test]
    async fn backend_timeout_fails_open_without_headers() {
        let _lock = auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (token, issuer, _server) =
            auth::signed_test_oidc_token(Uuid::new_v4(), "user-hang").await;
        auth::test_select_issuer(&issuer).await;
        let state = state_with(FakeBackend::new(FakeBehavior::Hang));
        let response = test_app(state)
            .oneshot(
                Request::builder()
                    .uri("/api/v1/probe")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get(RATE_LIMIT_HEADER_LIMIT).is_none());
    }

    #[tokio::test]
    async fn missing_or_invalid_token_skips_limiting() {
        let _lock = auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (token, issuer, _server) =
            auth::signed_test_oidc_token(Uuid::new_v4(), "user-invalid").await;
        auth::test_select_issuer(&issuer).await;
        let backend = FakeBackend::new(FakeBehavior::Allow { remaining: 1 });
        let state = state_with(backend.clone());
        for authorization in [None, Some("Bearer not-a-token".to_owned())] {
            let mut builder = Request::builder().uri("/api/v1/probe");
            if let Some(value) = authorization {
                builder = builder.header("authorization", value);
            }
            let response = test_app(state.clone())
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        assert_eq!(backend.calls(), 0);
        let _ = token;
    }

    /// Integration coverage against a real Redis (ERP-XD-013 bucket semantics,
    /// key contract, bounded TTL, NOSCRIPT recovery). Skips when
    /// `ARIMA_REDIS_TEST_URL` is unset; `ARIMA_REQUIRE_REDIS_TEST=1` turns the
    /// skip into a failure (CI qualification sets both).
    #[tokio::test]
    async fn redis_rate_limit_backend_qualification() {
        let require = env::var("ARIMA_REQUIRE_REDIS_TEST").is_ok_and(|value| value == "1");
        let url = env::var("ARIMA_REDIS_TEST_URL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let Some(url) = url else {
            if require {
                panic!("ARIMA_REDIS_TEST_URL is required when ARIMA_REQUIRE_REDIS_TEST=1");
            }
            eprintln!("skipping Redis rate-limit integration test: ARIMA_REDIS_TEST_URL is unset");
            return;
        };
        let backend = RedisRateLimitBackend::connect(&url)
            .await
            .expect("test Redis must accept connections");
        // A small capacity keeps the refill window (~30s per token) far
        // beyond any plausible test pause, so the deny assertion cannot flake.
        let capacity = 2u32;
        let config = RateLimitConfig {
            env_segment: "citest".to_owned(),
            read_per_min: capacity,
            write_per_min: capacity,
        };
        let limiter = RateLimiter {
            config: config.clone(),
            backend: Arc::new(backend.clone()),
        };
        let tenant = Uuid::new_v4();
        let subject = "qual-user";
        let key = rate_limit_key(&config, tenant, subject, RouteClass::Read);

        for attempt in 0..capacity {
            match limiter.check(tenant, subject, RouteClass::Read).await {
                Decision::Allowed { remaining, .. } => {
                    assert_eq!(
                        remaining,
                        capacity - 1 - attempt,
                        "attempt {attempt} must be allowed"
                    )
                }
                other => panic!("attempt {attempt} must be allowed, got {other:?}"),
            }
        }
        match limiter.check(tenant, subject, RouteClass::Read).await {
            Decision::Denied {
                retry_after_seconds,
                remaining,
                ..
            } => {
                assert!(retry_after_seconds >= 1);
                assert_eq!(remaining, 0);
            }
            other => panic!("3rd request must be denied, got {other:?}"),
        }
        // A different tenant gets an independent bucket (cross-tenant isolation).
        let other_tenant = Uuid::new_v4();
        match limiter.check(other_tenant, subject, RouteClass::Read).await {
            Decision::Allowed { remaining, .. } => {
                assert_eq!(
                    remaining,
                    capacity - 1,
                    "a new tenant starts with a full bucket"
                )
            }
            other => panic!("a new tenant must start with a full bucket, got {other:?}"),
        }

        let mut connection = backend.manager.clone();
        let exists: bool = redis::cmd("EXISTS")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .expect("EXISTS must succeed");
        assert!(
            exists,
            "bucket key must exist under the documented namespace"
        );
        let key_type: String = redis::cmd("TYPE")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .expect("TYPE must succeed");
        assert_eq!(key_type, "hash");
        let pttl: i64 = redis::cmd("PTTL")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .expect("PTTL must succeed");
        // The Lua applies ~10% jitter to the base TTL (61_000 ms), so the
        // observed TTL stays within [0.9, 1.1] x base.
        assert!(
            pttl > 0 && pttl <= 68_000,
            "bucket TTL must be bounded, got {pttl}"
        );

        // A flushed script cache must not break subsequent consumes (the
        // invocation re-uploads and retries).
        let _: () = redis::cmd("SCRIPT")
            .arg("FLUSH")
            .query_async(&mut connection)
            .await
            .expect("SCRIPT FLUSH must succeed");
        match limiter.check(tenant, subject, RouteClass::Read).await {
            Decision::Denied { .. } => {}
            other => panic!("must still be denied after SCRIPT FLUSH, got {other:?}"),
        }

        let _: Option<()> = redis::cmd("UNLINK")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .ok();
    }
}

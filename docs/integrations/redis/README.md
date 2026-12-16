# Redis integration for ARIMA

## Status

This directory describes an **optional integration boundary**. It does not mean Redis is currently used by the Rust API.

- PostgreSQL remains the authoritative store for finance, inventory, procurement, sales, tenant membership, audit, idempotency, and transactional outbox records.
- Redis is disposable infrastructure for derived data and coordination hints only.
- The Rust API currently has no Redis client dependency or Redis-backed application module.
- The local Redis service is isolated in a Compose override and is not part of the default development stack.

## Approved use cases

| Use case | Redis role | Required behavior |
|---|---|---|
| Read-heavy dashboard summaries | Short-lived cache | Rebuild from PostgreSQL; tenant-scoped keys; bounded TTL |
| Reference/configuration read models | Cache-aside | PostgreSQL remains authoritative; invalidate or expire after writes |
| Rate-limit counters | Atomic counters | Fail closed or use a documented local fallback according to endpoint risk |
| Best-effort coordination hints | Ephemeral keys | Never the only correctness or authorization control |
| Post-commit event fan-out | Optional Redis Streams adapter | Publish only after PostgreSQL commit; consumers deduplicate; outbox remains durable source |

Do not cache or treat Redis as authoritative for posted journals, balances, settlements, stock quantities, reservations, approvals, tenant authorization, idempotency completion, audit history, or outbox delivery state.

## Key naming

Use lowercase, colon-separated names and version the namespace:

```text
arima:cache:v1:tenant:{<tenant_uuid>}:dashboard:<resource>
arima:cache:v1:tenant:{<tenant_uuid>}:reference:<resource>:<id>
arima:ratelimit:v1:tenant:{<tenant_uuid>}:<operation>:<subject>
```

The tenant UUID must come from the authenticated server-side principal, never from an untrusted request parameter. Do not put access tokens, passwords, payment data, or personal data in key names or values.

The `{<tenant_uuid>}` hash tag keeps related tenant keys in one Redis Cluster slot if a future workload genuinely requires multi-key operations. Do not add hash tags to unrelated keys or introduce Redis Cluster for the MVP by default.

## Cache contract

1. Read PostgreSQL first on cache miss.
2. Cache only derived/read-model data that can be reconstructed.
3. Apply a finite TTL to every cache entry.
4. Include tenant identity and schema/version in every tenant-scoped key.
5. Invalidate affected keys after the authoritative PostgreSQL transaction commits.
6. Never report a business write as successful because a Redis write succeeded.
7. A Redis timeout, eviction, restart, or data loss must not corrupt or block authoritative business records.
8. Do not use stale cache data for permission checks, posting decisions, available-stock decisions, or financial calculations.

For cache-aside reads, use bounded connection pools, explicit connect/operation timeouts, and bounded retries. Avoid `KEYS`, unbounded `HGETALL`, and full-container reads on request paths; use cursor scans for maintenance tasks.

## Streams and the transactional outbox

Redis Streams are not a replacement for the PostgreSQL transactional outbox.

- Commit the business mutation and outbox event in one PostgreSQL transaction.
- The existing outbox worker remains responsible for durable delivery/retry semantics.
- A future Redis Streams adapter may fan out an already-committed event for low-latency consumers.
- Consumers must be idempotent and tolerate duplicate delivery and replay.
- If Redis is unavailable, the outbox event remains in PostgreSQL and can be delivered later.

Do not dual-write business state independently to PostgreSQL and Redis.

## Local development

Set a strong, throwaway local password in the ignored `.devcontainer/.env` file:

```dotenv
ARIMA_REDIS_PASSWORD=<random-local-secret>
ARIMA_REDIS_HOST_PORT=6379
```

Start only the optional Redis service:

```bash
docker compose \
  --env-file .devcontainer/.env \
  -f .devcontainer/compose.yaml \
  -f .devcontainer/compose.redis.yaml \
  --profile redis up -d redis
```

Check health:

```bash
docker compose \
  --env-file .devcontainer/.env \
  -f .devcontainer/compose.yaml \
  -f .devcontainer/compose.redis.yaml \
  exec redis sh -lc 'REDISCLI_AUTH="$ARIMA_REDIS_PASSWORD" redis-cli ping'
```

Expected response: `PONG`.

Stop Redis without affecting PostgreSQL:

```bash
docker compose \
  --env-file .devcontainer/.env \
  -f .devcontainer/compose.yaml \
  -f .devcontainer/compose.redis.yaml \
  --profile redis stop redis
```

The service binds its published port to loopback only, uses a private Compose network, disables RDB/AOF persistence, applies a bounded memory limit and an eviction policy, and requires authentication. It is a local cache fixture—not a production deployment configuration.

## Production security requirements

Before any production connection is introduced:

- Use a managed/private Redis endpoint with TLS certificate verification.
- Use a dedicated ACL identity with only the commands and key patterns required by the adapter.
- Store credentials in the deployment secret manager; never commit them or put them in tracked environment files.
- Restrict network ingress to the application environment.
- Set explicit connection, read/write, and pool limits.
- Define outage behavior and prove PostgreSQL-only operation for authoritative workflows.
- Monitor memory, evictions, rejected connections, connected clients, operation rate, latency, and cache hit/miss ratio.
- Do not expose Redis publicly or disable protected mode to make connectivity work.

## MVP scope boundary

This integration asset adds only an opt-in local Redis service and its operating contract. It intentionally does not:

- add a Redis crate to `rust-api/Cargo.toml`;
- add Redis startup/readiness dependencies to the API;
- change PostgreSQL migrations, RLS, roles, or tenant context;
- move outbox delivery to Redis;
- introduce Redis Cluster, Sentinel, Search, or a hosted Redis dependency;
- claim Redis application functionality or production qualification.

A Rust adapter should be added only with a concrete cache use case, bounded interfaces, tenant-isolation tests, outage/fallback tests, and exact-head CI qualification.

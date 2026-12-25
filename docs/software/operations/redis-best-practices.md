# Optional Redis cache and streams policy

Redis is optional, ephemeral and non-authoritative in ARIMA. PostgreSQL remains the only source of business, financial, inventory, audit, idempotency, outbox and authorization truth. The Rust API links a Redis client (`redis` 1.8, gated behind `ARIMA_REDIS_URL`) solely for the fail-open API rate limiter; the outbox worker and Python compatibility runtime link none. Adding further uses requires a measured cache/coordination need, bounded tests and a deployment configuration that stays correct when Redis is absent or fails.

Use this policy if Redis is introduced or changed. The local `redis` Compose profile and CI qualification step already follow it.

## Wiring boundary (2026-12-23 audit; rate limiter wired 2026-12-25)

The 2026-12-23 source audit found no Redis client dependency, runtime connection, rate limiter, search index or read-model projection in the Rust API, outbox worker or Python compatibility runtime. Since then the measured need for API rate limiting (`ERP-XD-013`) wired exactly one client: `rust-api/src/rate_limit.rs`, gated behind `ARIMA_REDIS_URL`, fail-open on every Redis error, timeout or invalid configuration, keyed by the namespace contract below, with unit tests plus Redis-backed integration tests (skipped unless `ARIMA_REDIS_TEST_URL` is set; `ARIMA_REQUIRE_REDIS_TEST=1` turns skips into failures in CI). The only other runtime cache remains the bounded in-memory JWKS cache in `rust-api/src/auth.rs`. The outbox worker and Python compatibility runtime link no Redis client. Redis remains optional infrastructure and PostgreSQL remains authoritative.

For further candidates, evaluate in order, with tenant-scoped keys and fail-open fallback to PostgreSQL:

1. **API rate limiting (`ERP-XD-013`) — implemented 2026-12-25** (`rust-api/src/rate_limit.rs`): per tenant/user/route-class token buckets returning `429` with `Retry-After` and `RateLimit-Limit`/`RateLimit-Remaining`/`RateLimit-Reset` headers; key prefix `arima:<env>:v1:tenant:<tenant-uuid>:ratelimit:<route-class>:<scope>`.
2. **Read-only report cache** — only posted-ledger/aging/statement queries after defining versioned invalidation and TTL jitter; never cache mutable financial state or authorization decisions.
3. **Bounded ephemeral coordination streams** — only non-authoritative event/notification hints; durable delivery, retries, dead-letter and replay stay in the PostgreSQL outbox and operator scripts.

## Decide the role first

- **Cache / ephemeral coordination:** the only allowed role. Enable eviction (`maxmemory` plus `allkeys-lru` or `allkeys-lfu`) and give every cache key a bounded TTL. Treat every miss, eviction or outage as a normal cache miss.
- **Not a durable store:** do not use Redis for balances, journals, stock, orders, receipts, idempotency records, outbox delivery, approvals, authorization decisions or any queue that must survive loss. Those remain PostgreSQL or the transactional outbox. If a future requirement appears to need a durable Redis store, stop and record an accepted ADR before adding it.
- **Streams:** bounded ephemeral coordination only. Trim at write time with `XADD ... MAXLEN ~ <bound>` or `MINID`, consume through groups with `XACK`, and recover abandoned pending entries with `XAUTOCLAIM`. Trimming does not clear pending entries, so monitor and resolve pending/dead consumers explicitly. A lost stream must not change a financial outcome.
- **Persistence for local/CI caches:** disable RDB/AOF snapshotting (`save ""`, `appendonly no`) and run without a persistent volume so a restart cannot be mistaken for durable storage. Use one logical database and prefix keys; avoid numbered databases because clustered and managed Redis may not provide them.

## Key and value contract

- Namespace every key: `arima:<env>:v1:tenant:<tenant-uuid>:<domain>:<purpose>[:<id>]`. Tenant IDs come only from verified claims or persisted tenant records, never raw request input. Do not include tokens, credentials or unnecessary personal data in keys.
- Keep values small (target tens of kilobytes) and bounded by response/size limits before serialization. For large payloads, store object data elsewhere and cache only a reference or compact projection.
- Bound collections. Keep hashes/lists/sets under roughly 10,000 members; split larger collections or store per-entity keys. Use `HMGET` for needed hash fields rather than `HGETALL`, and windowed `LRANGE`/`XRANGE` rather than `LRANGE 0 -1`/full stream scans.
- Write cache entries in one command with a TTL, for example `SET key value EX <ttl> NX` (or `PX`). Never follow `SET` with a separate `EXPIRE`. Add roughly 10% jitter to TTLs, using milliseconds for short TTLs, so bulk-loaded keys do not expire together.
- Negative-cache misses with a short TTL and an explicit sentinel; never cache an error as a successful business result.
- Never cache user/tenant authorization decisions across tenants or reuse a cache entry after tenant context changes.

## Commands and concurrency

- Never call `KEYS` in application code; use `SCAN` with a bounded `COUNT` and cursor paging, or an index set.
- Batch multi-key reads/writes with `MGET`/`MSET` in chunks of at most 1,000 keys, or pipeline bounded chunks. Check reply size before increasing chunk size; replies, not just commands, consume memory.
- Prefer one atomic command (`SET NX`, `INCR`, `SET ... NX PX`) for coordination. When a script is unavoidable, keep it short, declare every key through `KEYS`, pass values through `ARGV`, make it safe to rerun and pre-load/use `EVALSHA` with an `EVAL` fallback. `MULTI`/`EXEC` is not a rollback mechanism.
- Delete known large keys with `UNLINK`; `DEL` blocks the server while freeing memory.
- Bound every stream/queue from its first write. Do not call `MONITOR` in production or poll `XLEN`/`XPENDING`/`TTL` in tight loops.

## Connections and failure handling

- Reuse pooled connections. Bound pool size against server `maxclients`, set explicit connect/read/write timeouts and limit concurrent commands from each process.
- Reconnect with bounded exponential backoff and jitter. Retry only idempotent operations within a retry budget; do not blindly replay `INCR`, `LPUSH` or scripts that mutate state.
- Treat Redis as fail-open for business correctness: if Redis is unconfigured, slow or unavailable, fall back to PostgreSQL/embedded cache policy and keep API behavior correct. Never hold a database transaction open across a Redis call, and never rely on a Redis lock as the sole correctness control.
- Keep cache read/write paths observable (hit/miss/error/latency) without logging keys that contain personal data or credentials.

## Security and operations

- Production/hosted Redis must use TLS (`rediss://`) with certificate and hostname verification and credentials from the approved secret manager. Never put Redis URLs or passwords in Git, Compose files, browser assets, build arguments or logs.
- Use one ACL user per service with only the required commands and key-pattern scope, for example tenant-prefixed read/write commands and `-@dangerous`; disable or avoid the default user. Do not share the migration/admin identity with the API or worker.
- Local development may run the opt-in loopback Compose cache without persistence. It must not be exposed publicly or treated as staging/production infrastructure.
- Track the operational set: hit/miss ratio, memory versus `maxmemory`, `evicted_keys`, connected clients versus limit, and slow commands/latency. Keep persistence/backups out of scope because ARIMA does not store durable truth in Redis; configure eviction instead.

## Repository surfaces

- **Shared qualification script:** `scripts/qualification/redis-cache-qualification.sh` verifies cache mode (`maxmemory 64mb`, `allkeys-lru`, persistence disabled), namespaced tenant keys, `SET ... EX NX`, bounded TTLs, short negative caching, `MGET`, bounded streams, consumer-group recovery (`XAUTOCLAIM`/`XACK`) and `UNLINK` cleanup. It targets a running container via `REDIS_CONTAINER_ID` or local `redis-cli`; `REDIS_CONFIGURE=1` applies the cache policy to a default-configured service container, while the default mode requires the configured settings to already be present. Optional `REDIS_EXPECT_*` checks verify single database, lazy freeing, performance settings (THP disabled, user deletes/flushes lazy, client memory bounded to `10%`), hardened commands, data directory and client limit. Test keys are removed before and after each run so repeated checks are idempotent.
- **Isolated container lifecycle:** `scripts/qualification/redis-container-smoke.sh` executes the container task step by step: container runtime/Compose preflight (Docker Compose v2 or Podman with a Compose provider, auto-detected or forced with `ARIMA_CONTAINER_RUNTIME`), temporary non-secret Compose environment and ephemeral loopback port selection, Compose model validation, profile start, health/`PING` wait, container hardening assertions (non-root, read-only rootfs, `cap_drop: ALL`, `no-new-privileges`, memory/PID limits, tmpfs-only `/data`, no persistent mounts, log bounds, loopback port, labels), shared qualification, clean stop and cleanup with an exit trap.
- **Core CI qualification:** `.github/workflows/arima-core-qualification.yml` runs the shared script against its ephemeral Redis 7.4 service container inside `rust-core-qualification`, with `REDIS_CONFIGURE=1`.
- **Standalone GitHub Actions workflow:** `.github/workflows/redis-qualification.yml` is path-filtered on Redis policy, `.devcontainer/**` Compose/devcontainer, and qualification script changes (plus `arima-core-qualification.yml`), and supports `workflow_dispatch` on any branch. It has two jobs without needing PostgreSQL or the Rust toolchain: `redis-cache` runs the shared script against a digest-pinned Redis 7.4 service container, and `redis-compose-container` runs the step-by-step Compose container lifecycle smoke.
- **Local opt-in cache:** the `redis` profile runs a single logical database (`--databases 1`), loopback-only, with no persistent volume, RDB/AOF disabled, lazy eviction enabled and bounded memory plus `allkeys-lru`. Container hardening: non-root `999:999`, read-only root filesystem, `cap_drop: ALL`, `no-new-privileges`, `init`, `pids_limit: 64`, `mem_limit: 96m`, bounded `json-file` logs, no restart policy, tmpfs-only `/data` (`noexec,nosuid,size=8m`), `maxclients 256`, hardened debug/module commands disabled. Performance-safe cache settings: `disable-thp yes`, lazy freeing for eviction/expiration/server/user deletes/flushes, and `maxmemory-clients 10%` to bound client buffers; Redis I/O threads remain at the single-thread default until a measured workload justifies them. Use the local runner commands:

```bash
bash scripts/arima-rust.sh redis-up
bash scripts/arima-rust.sh redis-check
bash scripts/arima-rust.sh redis-down
```

`redis-up` waits for the healthcheck and does not start the API or database; `redis-check` verifies the Compose startup flags and container configuration via the shared expectations; `redis-down` stops and removes the container. The local runner and isolated smoke support Docker Compose v2 or Podman with a Compose provider; force selection with `ARIMA_CONTAINER_RUNTIME=docker|podman`. Use `ARIMA_REDIS_HOST_PORT=<port>` to override the loopback port. Do not add Redis to the default API dependency graph or expose port 6379 beyond `127.0.0.1`.

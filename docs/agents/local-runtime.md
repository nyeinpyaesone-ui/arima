# Local runtime: Rust API, Nginx and PostgreSQL

The Dev Container uses two Rust/Axum API instances behind Nginx and one local PostgreSQL 17 service with a persistent named volume. The Dev Container bootstrap provisions separate administrator, migration, runtime, outbox-worker and read-only `arima_ai` roles, applies the current Alembic schema lineage, and grants least-privilege access to the API, worker and AI tool paths. `arima_ai` receives only schema `USAGE` and column `SELECT` on `suppliers(id, tenant_id, code, name, is_active)` and `inventory_items(id, tenant_id, sku, name, base_uom, is_active)` (migration `0038_ai_inventory_search_tool`); no table-level SELECT, no writes, no other relations. Do not create a second database or use the administrator URL from the API.

## Build, setup and run

Run commands from the repository root on the Docker host:

```bash
# One command: generate local credentials if needed, provision PostgreSQL,
# apply the existing Alembic lineage, run qualification, build Rust release,
# and start both API instances behind Nginx.
bash scripts/arima-rust.sh up

# Re-run Rust-only formatting, Clippy and PostgreSQL-backed tests.
bash scripts/arima-rust.sh check

# Restart both API instances from the current release binary.
bash scripts/arima-rust.sh start

# Follow API and proxy logs.
bash scripts/arima-rust.sh logs

# Stop API/proxy containers without deleting or stopping the database volume.
bash scripts/arima-rust.sh down
```

The individual `setup`, `build`, and `run` commands are also available. `run` starts a foreground API process in app-1. The orchestrated `up` command starts the release binary in both app containers and verifies PostgreSQL readiness through Nginx. The `start` command restarts processes previously launched by this runner so a newly built binary is not silently shadowed by an older process. Nginx adds an `X-Arima-Upstream` response header for local routing diagnostics. The dual-instance failover script (`scripts/qualification/test-nginx-runtime.sh`) is a manual local qualification; the core CI workflow does not currently execute it.

The Compose stack exposes:
- PostgreSQL: `127.0.0.1:5432` (or `ARIMA_DB_HOST_PORT`), persisted in `arima-postgres-data`.
- Rust API direct: `127.0.0.1:8000`.
- Nginx load balancer: `127.0.0.1:8080` (least-connections across both API instances).

Then use `http://localhost:8080/app/` through the load balancer or `http://localhost:8000/app/` directly to reach app-1. Health endpoints are available at `/health/live` and `/health/ready`.

Nginx distributes requests across `app-1` and `app-2` using least-connections, with passive failure handling and bounded retry to the other instance. Both API instances share the same PostgreSQL database and credentials; do not store authoritative session or business state in process memory. Nginx forwards requests over the private Compose network. PostgreSQL is not exposed through Nginx and remains bound to loopback on the host. This is a local development topology, not a production deployment or TLS termination configuration.

## Optional Redis cache

Redis is not a dependency of the current API, outbox worker or Python compatibility runtime. An opt-in `redis` Compose profile is available for local cache/coordination experiments only. The container is hardened for disposable cache use: non-root UID/GID `999:999`, read-only root filesystem, `cap_drop: ALL`, `no-new-privileges`, init process, `pids_limit: 64`, `mem_limit: 96m`, bounded JSON-file logs (3 × 10 MB), no restart policy, loopback-only port binding (`127.0.0.1:${ARIMA_REDIS_HOST_PORT:-6379}`), tmpfs-only `/data` (`noexec,nosuid,size=8m`), no persistent volume, RDB/AOF persistence disabled, one logical database, `maxmemory 64mb`, `allkeys-lru`, bounded `maxclients 256`, lazy freeing (including user deletes/flushes), THP disabled, client buffers bounded to `10%`, and debug/module commands disabled. It does not force Redis I/O threads because the 64 MB single-node cache is single-threaded by design and extra threads would add overhead without measured load.

### Step-by-step Redis container tasks

```bash
# 1. Preflight: working container runtime plus Compose v2/provider.
#    Docker: docker compose version && docker info >/dev/null
#    Podman: podman info >/dev/null && (podman compose version || podman-compose --version)
#    Runtime is auto-detected; force one with ARIMA_CONTAINER_RUNTIME=docker|podman.
docker compose version && docker info >/dev/null

# 2. Start the opt-in cache container and wait for its healthcheck.
bash scripts/arima-rust.sh redis-up

# 3. Verify startup configuration, container flags, tenant keys, TTLs and Streams.
bash scripts/arima-rust.sh redis-check

# 4. Stop and remove the cache container (no persistent data is kept).
bash scripts/arima-rust.sh redis-down
```

Both Docker Compose v2 and Podman with a Compose provider are supported; `scripts/arima-rust.sh` and the smoke script auto-detect Docker first, then Podman, and accept `ARIMA_CONTAINER_RUNTIME=docker|podman` to force a runtime. `redis-up` generates local credentials only if `.devcontainer/.env` is missing; it does not start the API or database, and waits for the container healthcheck before returning. Override the loopback port with `ARIMA_REDIS_HOST_PORT=<port>` when 6379 is occupied. `redis-check` verifies the running container's startup cache settings (`maxmemory 64mb`, `allkeys-lru`, persistence disabled, one logical database, lazy eviction, hardened commands, `/data`, `maxclients 256`) and the tenant-key/TTL/Streams qualification script shared with CI. The qualification script removes its test keys at start and on exit, so repeated checks are idempotent.

To run the complete isolated lifecycle without touching an existing dev stack, use the same steps as one self-cleaning script:

```bash
bash scripts/qualification/redis-container-smoke.sh
# Or force Podman on a host where both runtimes are installed:
ARIMA_CONTAINER_RUNTIME=podman bash scripts/qualification/redis-container-smoke.sh
```

It creates a temporary non-secret Compose environment, selects an ephemeral loopback port, validates the Compose model, starts an isolated project, waits for health, asserts the container hardening bounds, runs the cache/Streams qualification, verifies clean stop and removes the project and temporary files on exit. On Podman the script uses `podman compose` when that provider is usable, otherwise `podman-compose`, and requires working rootless user namespaces. The path-filtered/manual GitHub Actions workflow `.github/workflows/redis-qualification.yml` runs both the service-container qualification and this Compose lifecycle job.

Never treat Redis as durable storage or expose it beyond loopback. Key naming, bounded TTLs, ACL/TLS requirements for hosted use, fail-open behavior and qualification expectations are in [Redis cache and streams policy](../software/operations/redis-best-practices.md).

## Database safety

- Keep `.devcontainer/.env` private; the setup script creates unique local credentials and sets restrictive file permissions.
- Use `RUST_DATABASE_URL` for the Rust API and `MIGRATION_DATABASE_URL` only for schema migrations.
- `ARIMA_DB_AI_URL` is optional and uses the read-only `arima_ai` role when set; when unset, AI tool execution falls back to the runtime pool.
- Never publish PostgreSQL on a public interface or place administrator/migrator credentials in the API container.
- Do not remove the `arima-postgres-data` volume to reset the stack; that destroys local database state.
- This local runner does not change the root Python production Dockerfile, hosted database, secrets, or deployment configuration. Rust cutover remains gated by parity, independent review, staging and recovery evidence.

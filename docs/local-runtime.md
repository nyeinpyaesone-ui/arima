# Local runtime: Rust API, Nginx and PostgreSQL

The Dev Container uses two Rust/Axum API instances behind Nginx and one local PostgreSQL 17 service with a persistent named volume. The existing bootstrap script creates separate administrator, migration, runtime and outbox-worker roles, applies the current Alembic schema lineage, and grants the API least-privilege access. Do not create a second database or use the administrator URL from the API.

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

## Database safety

- Keep `.devcontainer/.env` private; the setup script creates unique local credentials and sets restrictive file permissions.
- Use `RUST_DATABASE_URL` for the Rust API and `MIGRATION_DATABASE_URL` only for schema migrations.
- Never publish PostgreSQL on a public interface or place administrator/migrator credentials in the API container.
- Do not remove the `arima-postgres-data` volume to reset the stack; that destroys local database state.
- This local runner does not change the root Python production Dockerfile, hosted database, secrets, or deployment configuration. Rust cutover remains gated by parity, independent review, staging and recovery evidence.

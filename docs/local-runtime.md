# Local runtime: Rust API, Nginx and PostgreSQL

The Dev Container uses two Rust/Axum API instances behind Nginx and one local PostgreSQL 17 service with a persistent named volume. The existing bootstrap script creates separate administrator, migration, runtime and outbox-worker roles, applies the current Alembic schema lineage, and grants the API least-privilege access. Do not create a second database or use the administrator URL from the API.

## Start

Open the repository in its Dev Container. The existing `scripts/dev-env-setup.sh` prepares `.devcontainer/.env`, starts PostgreSQL, waits for readiness, provisions roles, applies migrations and runs the configured checks.

The Compose stack exposes:
- PostgreSQL: `127.0.0.1:5432` (or `ARIMA_DB_HOST_PORT`), persisted in `arima-postgres-data`.
- Rust API direct: `127.0.0.1:8000`.
- Nginx load balancer: `127.0.0.1:8080` (least-connections across both API instances).

Both API services remain interactive development environments and intentionally start with `sleep infinity`. From the repository host terminal, start one API process in each service:

```bash
compose=(docker compose --env-file .devcontainer/.env --file .devcontainer/compose.yaml)
"${compose[@]}" exec -d app-1 cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
"${compose[@]}" exec -d app-2 cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

Then use `http://localhost:8080/app/` through the load balancer or `http://localhost:8000/app/` directly to reach app-1. Health endpoints are available at `/health/live` and `/health/ready`. Inspect the API processes with `"${compose[@]}" logs app-1 app-2 nginx`.

Nginx distributes requests across `app-1` and `app-2` using least-connections, with passive failure handling and bounded retry to the other instance. Both API instances share the same PostgreSQL database and credentials; do not store authoritative session or business state in process memory. Nginx forwards requests over the private Compose network. PostgreSQL is not exposed through Nginx and remains bound to loopback on the host. This is a local development topology, not a production deployment or TLS termination configuration.

## Database safety

- Keep `.devcontainer/.env` private; the setup script creates unique local credentials and sets restrictive file permissions.
- Use `RUST_DATABASE_URL` for the Rust API and `MIGRATION_DATABASE_URL` only for schema migrations.
- Never publish PostgreSQL on a public interface or place administrator/migrator credentials in the API container.
- Do not remove the `arima-postgres-data` volume to reset the stack; that destroys local database state.

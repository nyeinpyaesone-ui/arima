# ARIMA Dev Container

## Target architecture

Rust is the final API runtime target (Axum/Tokio/SQLx). Python/FastAPI and Alembic remain temporarily available as the behavioral-parity implementation and the authoritative existing migration runner. Do not remove them until Rust API, security, migration, and recovery parity is independently qualified.

## Start

1. Open this repository in VS Code and choose **Dev Containers: Reopen in Container**, or create a Codespace from the `arima` branch.
2. Before Compose starts, `initializeCommand` runs `scripts/dev-env-setup.sh --generate-env-only`. It creates an ignored root `.env` with three independent 192-bit local database passwords and file mode `0600`. Existing local credentials are preserved.
3. Wait for the Dev Container feature and `postCreateCommand` bootstrap to finish. The post-create step runs:

   ```bash
   bash scripts/dev-env-setup.sh --in-container
   ```

4. Start the Rust API:

   ```bash
   RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo run --manifest-path rust-api/Cargo.toml
   ```

5. Check:
   - `GET http://localhost:8000/health/live`
   - `GET http://localhost:8000/health/ready`
   - `GET http://localhost:8000/api/v1/me` (requires a valid OIDC bearer token and provisioned tenant identity)

The Dev Container forwards API port 8000 and PostgreSQL port 5432. The database is PostgreSQL 18.

## Environment and database roles

- `ARIMA_DB_ADMIN_*`: disposable local PostgreSQL bootstrap administrator; not an application identity.
- `MIGRATION_DATABASE_URL`: separate `arima_migrator` connection used only by Alembic.
- `RUST_DATABASE_URL` / `DATABASE_URL`: non-owner `arima_runtime` connection with `NOBYPASSRLS`.
- `ARIMA_OIDC_ISSUER` and `ARIMA_OIDC_AUDIENCE`: optional for starting the API, required for protected API requests. Use a real development OIDC tenant/provider; do not invent production values.

Compose has no predictable password fallback. Missing credentials stop container creation instead of starting PostgreSQL with shared default passwords. The generated `.env` is local to the workspace and ignored by Git. Never copy local credentials into GitHub or Render.

The bootstrap creates a new named local volume, `arima-postgres-data-rust-roles`, so the earlier development volume is not overwritten or deleted. The script runs the existing Alembic migration lineage and applies explicit runtime grants. It keeps the runtime role away from direct writes to `stock_balances`, and prevents updates/deletes to append-only audit and stock movement rows. Re-run the bootstrap after changing the local schema/grants.

## Validation

The bootstrap runs Python Ruff/pytest parity checks and Rust fmt/Clippy/tests. The CI Dev Container smoke job skips Rust checks because a plain Compose build does not apply Dev Container Features; the dedicated Rust CI job validates Rust separately.

A passing bootstrap is not full Rust parity or production qualification. The Rust API currently implements health/readiness and `GET /api/v1/me`; accounting and inventory endpoints remain to be ported.

## Production boundary

The root production Dockerfile and Render service remain on the existing Python runtime until Rust parity, the dedicated runtime-role/RLS tests, staging, backup/restore, and independent review pass. This Dev Container does not connect to a remote database or mutate Render.

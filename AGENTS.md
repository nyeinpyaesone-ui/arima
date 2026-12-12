# AGENTS.md

Compact repo guidance. Detailed rules live in `README*`, `docs/`, and the global workspace standards (`~/.config/opencode/AGENTS.md`).

## Architecture

- Rust (Axum, crate/package `arima-api` in `rust-api/`) is the canonical backend; the toolchain is pinned by `rust-toolchain.toml` (channel 1.100.1, with rustfmt and clippy components).
- Modules intentionally stay under `rust-api/src/`; the outbox worker binary lives at `rust-api/src/bin/outbox-worker.rs`.
- The target Rust layout (`api/`, `identity/`, `domains/<context>/`, `infrastructure/postgres/`, `integrations/`, `workers/`, `observability/`) is defined in `docs/architecture/repository-structure.md`; do not create empty directories or move modules solely to make the tree resemble this target.
- `app/` (Python/FastAPI) is the compatibility and behavioral-parity reference until cutover gates pass (reviewed Rust image, verified `/health/ready`, independent Rust/PostgreSQL/security review, staging, backup/restore, explicit approval). The root `Dockerfile` stays on Python during parity work.
- Modular monolith only: no services, broker, K8s, or frontend tree without an accepted ADR; keep domain/application rules, HTTP transport, persistence, and external adapters separated; ADRs are append-only in spirit (supersede by a new ADR).
- PostgreSQL is authoritative. `migrations/` (Alembic) is the single schema lineage; never rename or reorder applied revisions, do not introduce SQLx migrations in parallel, and never edit an applied migration (add a forward correction).
- `supabase/` is Supabase project config, source-controlled tenant-hook auth SQL, and DB tests; the remote Supabase project is separate; the local tenant hook is disabled.
- `web/` is a dependency-free browser preview, served by the Rust API at `/app/`.
- `api/openapi.yaml` is the OpenAPI contract. Every registered HTTP method must have a matching path and operation; `scripts/qualification/check-openapi-coverage.sh` checks Rust route-to-OpenAPI method coverage, including `/api/v1` router mounting (requires `python3`). This gate does not prove request/response schema or runtime behavior parity; keep those contracts and tests aligned separately.
- New behavior goes into the owning module and shared domain primitives; do not register duplicate routes or copy domain logic into another module.

## Commands

Dependency-sensitive steps use `--locked`; clippy denies warnings.

Rust:
- fmt: `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`
- clippy: `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`
- tests: with `RUST_DATABASE_URL` (handler tests) and `ARIMA_DB_ADMIN_URL` (DB-backed unit tests) set to reachable PostgreSQL URLs: `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features`
- single test (substring filter): `cargo test --manifest-path rust-api/Cargo.toml --locked contract::tests::pagination_accepts_bounded_request`
- locked metadata: `cargo metadata --manifest-path rust-api/Cargo.toml --locked --no-deps --format-version 1`
- release build: `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api`
- outbox worker release build: `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker`
- OpenAPI coverage: `bash scripts/qualification/check-openapi-coverage.sh`

## Local stack

- Requires Docker Engine and Compose v2 on the Docker host; bootstrap creates `.devcontainer/.env`.
- host bootstrap: `bash scripts/dev-env-setup.sh --generate-env-only`
- inside the Dev Container: `bash scripts/dev-env-setup.sh --in-container`
- `bash scripts/arima-rust.sh <command>`; commands: setup, build, check, run, start, up, logs, down. `check` runs fmt, clippy, and DB-backed tests.
- Do not delete `.devcontainer/.env` while retaining the PostgreSQL volume; setup fails closed.
- Local topology: two Rust API instances behind Nginx (least-connections, passive failover, bounded retry); API direct at `127.0.0.1:8000`, Nginx at `127.0.0.1:8080`; both instances share the PostgreSQL database (no per-process state); do not remove the `arima-postgres-data` volume to reset.
- The outbox worker is opt-in via the `outbox` Compose profile and is not started by the default workspace; it requires `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS except loopback) and `ARIMA_OUTBOX_WEBHOOK_SECRET` (>= 32 characters).

## Python parity

- Use the `.venv` created by bootstrap; pyproject sets ruff line-length 100, target py312; pytest testpaths `tests`, addopts `-q`; DB-backed tests skip unless `DATABASE_URL` or `RUST_DATABASE_URL` is set.
- `.venv/bin/ruff check app migrations tests`
- `.venv/bin/pytest`

## Route mounting

- Version REST resources under `/api/v1`. Business routes are declared without the `/api/v1` prefix in `.route(...)` across `rust-api/src/*.rs`, but `main.rs` nests all business routers under `/api/v1` (`Router::nest("/api/v1", ...)`). Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are top-level; the preview route is registered as `/app/` while the spec path is `/app` (no trailing slash).
- `api/openapi.yaml` documents business paths with the `/api/v1` prefix; the coverage script accepts either the unprefixed or the `/api/v1`-prefixed candidate for business routes.

## Environment

- DB connections: `RUST_DATABASE_URL` (or legacy `DATABASE_URL`) for the Rust API; `MIGRATION_DATABASE_URL` for Alembic; `ARIMA_OUTBOX_DATABASE_URL` for the outbox worker. The Rust API requires one of the first two and reads `PORT` for the bind (default 10000).
- OIDC: issuer from `SUPABASE_URL` or `ARIMA_OIDC_ISSUER`; audience `authenticated` (or `ARIMA_OIDC_AUDIENCE`); tenant claim `tenant_id` (or `ARIMA_OIDC_TENANT_CLAIM`). The API can start without OIDC, but protected requests fail closed.
- The Supabase tenant-claim hook (disabled locally) requires a trusted admin provisioning service to write `public.arima_tenant_memberships` and set `auth.users.raw_app_meta_data.active_tenant_id`; memberships are keyed by `(auth_user_id, tenant_id)` and only `status = 'active'` may be selected; never use `user_metadata`; missing, malformed, suspended, revoked, or unknown membership fails token issuance closed. The hook emits only the `tenant_id` claim (as a UUID); permissions are resolved from the API's own database after issuer, subject and tenant verification.

## Testing

- Rust tests need a reachable PostgreSQL: DB-backed unit tests use `ARIMA_DB_ADMIN_URL`; the outbox integration test uses `ARIMA_DB_ADMIN_URL` and `ARIMA_OUTBOX_DATABASE_URL`; `GET /health/ready` requires a successful `SELECT 1`, `GET /health/live` does not.
- A passing Rust health/auth slice test is not evidence of full backend parity; parity is the Python suite plus CI PostgreSQL-backed readiness and Dev Container Compose smoke tests.
- Qualification entrypoints: `scripts/qualification/` (Rust/PostgreSQL, recovery, nginx, outbox worker, Supabase RLS/tenant hook, OpenAPI coverage), wired by `.github/workflows/`.
- PRs must record scope, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback approach and remaining gaps.

## Constraints

- Financial and inventory writes must be tenant-scoped, permission-checked, idempotent, and audited in the same transaction; posted journals, stock movements, and audit records must remain immutable.
- Establish tenant context transaction-locally via `set_config('app.tenant_id', ...)`; do not use session-persistent tenant state with pooled connections.
- Outbox delivery is at-least-once: the destination must deduplicate on the `Idempotency-Key` / `X-Arima-Event-Id`; keep webhook credentials in the secret manager (`ARIMA_OUTBOX_WEBHOOK_SECRET`, at least 32 characters), never in `.devcontainer/.env`.
- The outbox worker is an independent Rust process; it reads only through the narrowly granted `arima_outbox_*` database functions and signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; it delivers at most eight events concurrently and its lease must exceed the 10-second HTTP request timeout.

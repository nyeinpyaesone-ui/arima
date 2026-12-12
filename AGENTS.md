# AGENTS.md

## Runtime and boundaries

- `rust-api/` is the canonical Rust 2024/Axum/Tokio backend (`arima-api`); Rust toolchain is pinned in root `rust-toolchain.toml` (1.100.1). Use `rust-api/Cargo.lock` and `--locked`.
- The root `app/` Python/FastAPI implementation is a compatibility and behavioral-parity reference until the documented Rust cutover gates pass. Do not remove it or switch the root `Dockerfile`/live runtime as part of ordinary feature work.
- The backend is one modular monolith. Keep new behavior in its owning `rust-api/src/*.rs` module; `main.rs` wires routers and nests business routers under `/api/v1`. Service endpoints (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are mounted at the top level.
- `web/` is a dependency-free browser preview served by Axum at `/app/`; it is not a separate frontend build and currently uses demo fixtures.
- `api/openapi.yaml` is the OpenAPI contract. Every registered HTTP method must have a matching path and operation; `scripts/qualification/check-openapi-coverage.sh` checks Rust route-to-OpenAPI method coverage, including `/api/v1` router mounting (requires `python3`). This gate does not prove request/response schema or runtime behavior parity; keep those contracts and tests aligned separately.
- PostgreSQL is authoritative. Alembic under `migrations/` is the only schema history during the Rust port; SQLx is the Rust data-access layer, not a second migration system. Never rewrite an applied migration—add a forward revision.
- `supabase/` contains source-controlled SQL/config and local qualification, not the remote project. The tenant-claim hook is disabled locally pending trusted tenant-membership provisioning; protected API requests fail closed without valid OIDC/JWKS configuration.

## Local setup and execution

- Requires a Docker-compatible `docker` CLI and Compose v2 (`docker compose`). Use Docker Engine or a Podman setup that exposes this compatible CLI/plugin; the bootstrap invokes `docker compose` directly. From the repo root, generate local credentials on the host: `bash scripts/dev-env-setup.sh --generate-env-only`; then reopen the Dev Container. Its `postCreateCommand` runs `bash scripts/dev-env-setup.sh --in-container`.
- Host-based full bootstrap: `bash scripts/dev-env-setup.sh`. It provisions local PostgreSQL roles, applies Alembic migrations/grants, and runs Python/Rust checks. It does not target production.
- Keep `.devcontainer/.env` with its matching `arima-postgres-data` volume. If the volume exists but the credential file is missing, restore the matching credentials; do not generate replacements or delete the volume to “reset” the database.
- `bash scripts/arima-rust.sh <command>` is the Compose runner: `setup`, `build`, `check`, `run`, `start`, `up`, `logs`, `down`. `up` performs setup, release build, then starts two API processes behind Nginx. `down` stops app/Nginx containers but preserves PostgreSQL data.
- Local direct API is port 8000; Nginx is port 8080; browser preview is `http://localhost:8080/app/`. PostgreSQL is exposed on the configured host port (default 5432).
- The outbox worker is opt-in: `docker compose --profile outbox --env-file .devcontainer/.env --file .devcontainer/compose.yaml up -d outbox-worker`. It needs `ARIMA_OUTBOX_WEBHOOK_URL` and `ARIMA_OUTBOX_WEBHOOK_SECRET` (at least 32 characters); use HTTPS except loopback development. Do not put webhook secrets in Git or `.devcontainer/.env`.

## Verification commands

Run from the repository root; dependency-sensitive Cargo commands must stay locked:

```bash
cargo metadata --manifest-path rust-api/Cargo.toml --locked --no-deps --format-version 1
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
bash scripts/qualification/check-openapi-coverage.sh
.venv/bin/ruff check app migrations tests
.venv/bin/pytest
```

- Rust tests are not all database-free: provide a reachable isolated PostgreSQL via `RUST_DATABASE_URL`; DB-backed unit tests also use `ARIMA_DB_ADMIN_URL`. Do not point qualification or bootstrap scripts at production.
- `scripts/qualification/run-rust-qualification.sh` additionally requires `psql` and `pg_isready`, checks the connected role is exactly `arima_runtime` with neither superuser nor RLS-bypass privileges, then runs locked metadata, fmt, Clippy and tests.
- Python test configuration is in `pyproject.toml`: pytest discovers `tests/`, runs quiet, and DB tests skip unless `DATABASE_URL` or `RUST_DATABASE_URL` is set; Ruff uses Python 3.12 and 100-character lines.
- CI qualification is defined in `.github/workflows/arima-core-qualification.yml`; focused Supabase, RLS and PHP checks have separate workflows. Verify results against the exact commit SHA—startup failures, skipped jobs, stale-head runs, or queued runs are not passing evidence.

## MVP v0.1.0 delivery and Git integration

- Treat `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` as the canonical v0.1.0 scope and execution sequence; `README.md` is the project overview. Keep this file as concise, enforceable agent guidance. Resolve contradictions by inspecting implementation, CI and the roadmap; do not invent scope or claim documentation proves implementation.
- Deliver complete, auditable business workflows in dependency order. A route, schema, UI screen, module, passing unit test or merged PR alone does not establish domain completion or release readiness.
- Treat every open PR as a candidate contribution, not a merge queue. Inspect exact base/head SHAs, full file diff, commit ancestry, migration/API-contract impact, review threads and exact-head CI before selecting an integration strategy.
- Prefer normal PR integration when a branch is coherent and qualified. Use `git cherry-pick -x` only for reviewed, self-contained commits that are safe to transplant. Rebase only when the branch owner/workflow permits rewriting history. Never blindly merge or cherry-pick an entire PR, force-push shared branches, or create duplicate PRs for the same work.
- Keep Alembic history immutable: never cherry-pick edits to already-applied revisions or modify an applied migration. Recover only forward-compatible source changes and add a new forward migration when required.
- Qualify the exact proposed commit SHA, not an earlier workflow run or moving branch label. Record the command, environment, SHA and outcome. Pending, skipped, failed, startup-failed, zero-job or stale-head checks are not passing evidence.
- For affected workflows require PostgreSQL-backed business tests, tenant-isolation/RLS checks using a non-owner, non-superuser `NOBYPASSRLS` runtime role, idempotency/rollback/concurrency checks, and OpenAPI request/response alignment. Run locked Rust fmt, Clippy and tests plus relevant integration/qualification scripts.
- Use these delivery states precisely: `IMPLEMENTED`, `TESTED`, `INDEPENDENTLY_REVIEWED`, `STAGING_QUALIFIED`, `RELEASE_APPROVED`. Never infer a later state from an earlier one.
- Preserve the Python/FastAPI compatibility runtime until Rust parity, independent security/domain review, staging, backup/restore, rollback and explicit cutover approval are evidenced. Do not create infrastructure, change secrets/environments, apply live migrations or deploy without explicit authorization.

## Non-negotiable data and release constraints

- Runtime and worker database roles must be non-superuser, `NOBYPASSRLS`, and must not own protected business tables. Use transaction-local tenant context (`set_config('app.tenant_id', ...)`); never persist tenant state on pooled sessions.
- Every sensitive business/financial mutation must be tenant-scoped, permission-checked, transactional, idempotent where retryable, and audited in the same transaction. Posted journals, stock movements and audit records are immutable; use exact decimal types, not floats, for money or quantities.
- Do not hold database transactions across network calls. Outbox delivery is at-least-once; receivers must deduplicate using `Idempotency-Key` / `X-Arima-Event-Id`.
- AI integrations are optional and policy-gated; they may read authorized context and propose work, but must not bypass domain authorization or autonomously commit ERP business writes.
- No production secrets, remote migrations, live service changes, deployment/cutover, or destructive production operations without explicit authorization. Rust cutover requires parity, security review, staging, backup/restore and rollback evidence, and release approval.
- Keep changes scoped; do not add Redis, brokers, microservices, Kubernetes, or parallel branches for the same work without measured need and an accepted decision.

## Additional operational invariants

- Preserve the root Python/FastAPI parity gate until Rust cutover is explicitly approved. A passing Rust health/auth slice is not proof of business parity; qualify Python behavior, Rust/PostgreSQL integration, Dev Container Compose smoke tests, backup/restore, and recovery.
- Route detail: business routers are declared without the /api/v1 prefix and nested under /api/v1 by main.rs; /, /health/*, /app/*, and /api/v1/me are top-level service routes. The preview is registered at /app/ while OpenAPI uses /app.
- Rust DB environment: RUST_DATABASE_URL (or legacy DATABASE_URL) is for the API; MIGRATION_DATABASE_URL is for Alembic; ARIMA_OUTBOX_DATABASE_URL is for the worker. The API reads PORT (default 10000). OIDC issuer comes from SUPABASE_URL or ARIMA_OIDC_ISSUER; audience defaults to authenticated; tenant claim defaults to tenant_id. Missing OIDC configuration must fail protected requests closed.
- Test requirements: handler tests need reachable RUST_DATABASE_URL; DB-backed unit tests need ARIMA_DB_ADMIN_URL; outbox integration tests need both ARIMA_DB_ADMIN_URL and ARIMA_OUTBOX_DATABASE_URL. /health/ready must prove a successful SELECT 1; /health/live must not depend on PostgreSQL.
- Use the .venv from bootstrap for Python checks. DB-backed Python tests skip only when neither DATABASE_URL nor RUST_DATABASE_URL is configured; do not mistake skipped DB tests for successful integration qualification.
- Tenant-hook invariant: trusted admin provisioning must populate public.arima_tenant_memberships and auth.users.raw_app_meta_data.active_tenant_id. Membership identity is (auth_user_id, tenant_id); only status = active is selectable. Never trust user_metadata. Missing, malformed, suspended, revoked, or unknown membership must fail token issuance closed. The hook emits only the UUID tenant_id; the API resolves permissions from its own database after issuer, subject and tenant verification. Keep the hook disabled until this complete path is implemented and tested.
- Sensitive writes must establish tenant context transaction-locally with set_config('app.tenant_id', ...); never use session-persistent tenant state with pooled connections. Financial and inventory writes must be tenant-scoped, permission-checked, idempotent and audited in the same transaction. Posted journals, stock movements and audit records remain immutable.
- Outbox delivery is at-least-once. Consumers deduplicate on Idempotency-Key / X-Arima-Event-Id. The worker reads only through narrowly granted arima_outbox_* database functions, signs a short-lived HS256 JWT in X-Arima-Delivery-Token, delivers at most eight events concurrently, and requires a lease longer than its 10-second HTTP timeout. Keep ARIMA_OUTBOX_WEBHOOK_SECRET (minimum 32 characters) in the secret manager, never in .devcontainer/.env.
- Never hold a database transaction across network calls. Keep AI integrations optional and policy-gated; agents may read authorized context and propose work but may not bypass domain authorization or autonomously commit ERP business writes.
- PR evidence must state scope, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback approach and remaining gaps. Exact-head checks only; startup failures, skipped jobs, stale-head runs and queued jobs are not passing evidence.
- No production secrets, remote migrations, live service changes, deployment/cutover, or destructive production operations without explicit authorization. Do not add services, brokers, Kubernetes, Redis dependencies or parallel migration systems without an accepted ADR and measurable need.

# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions for agents working in this repo. `README.md` is orientation; `docs/agents/ENGINEERING-PLAYBOOK.md` owns lifecycle/review; `docs/agents/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json` instructions. `docs/software/user/` is end-user guidance, not engineering policy.

Keep this file stable: volatile facts (migration head, toolchain/dependency versions) are referenced or derived, never duplicated here.

## Source of truth

- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` — enterprise domain scope and requirements
- `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` — MVP scope, implementation order, status, blockers, acceptance evidence
- `docs/agents/ENGINEERING-PLAYBOOK.md` and `docs/agents/CODING-STANDARDS.md` — engineering execution and review policy
- `docs/software/architecture/` and its ADRs — technical boundaries and approved decisions

## Architecture at a glance

- **Rust is canonical:** `rust-api/` is a bin-only crate (no workspace root, no lib target) with two binaries: `arima-api` (`src/main.rs`) and `outbox-worker` (`src/bin/outbox-worker.rs`). Every cargo command needs `--manifest-path rust-api/Cargo.toml --locked`.
- **Toolchain:** `rust-toolchain.toml` pins the Rust toolchain (channel, profile, components); `.python-version` pins the Python version for Alembic/Python parity tests.
- **`web/`:** vanilla HTML/CSS/JS embedded via `include_str!` in `rust-api/src/main.rs` and served at `/app/` — editing `web/` requires rebuilding the Rust API.
- **`app/`:** Python/FastAPI parity runtime (cutover roadmap-gated).
- **PostgreSQL is authoritative:** Alembic `migrations/` is the single schema lineage; SQLx is the data-access layer, not a second migration system. The migration head lives in `migrations/versions/`.
- **Modular monolith only:** no new services, brokers, mandatory infra, frontend build systems, or alternative migration systems without an accepted ADR.
- **Kubernetes staging** is the accepted deploy platform (ADR-011, ADR-014).
- **API contract:** `api/openapi.yaml`; business routes omit `/api/v1` in `.route(...)`, nested under `/api/v1` by `rust-api/src/main.rs`.
- **AI boundary:** app-layer, allowlisted read-only tools only (fixed arg schema, permission-checked, tenant-scoped); no MCP endpoint wired. The `arima_ai` role has only schema `USAGE` plus column `SELECT` on exactly the columns allowlisted tools read. Tool reads use the `ARIMA_DB_AI_URL` pool when set, otherwise fall back to the main pool (tenant context is transaction-local on either). Current allowlisted tool: `procurement.search_suppliers` (permission `procurement.suppliers.read`, columns `id, code, name, is_active` on `suppliers`).

## Commands (run from the repo root)

Local stack (Docker Engine + Compose v2, or Podman with a Compose provider):

- `bash scripts/arima-rust.sh up` — generate `.devcontainer/.env`, provision DB roles, apply Alembic migrations, run grants/security verification, build and start both API instances behind Nginx at `http://localhost:8080/app/`
- `bash scripts/arima-rust.sh down` — stop API and Nginx; preserve the PostgreSQL volume
- `bash scripts/arima-rust.sh check` — in-container fmt, clippy, and PostgreSQL-backed tests
- `bash scripts/arima-rust.sh {build,start,logs,redis-up,redis-check,redis-down}`

Rust (every cargo command needs `--manifest-path rust-api/Cargo.toml --locked`):

- `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`
- `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features`
- `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api` (also `--bin outbox-worker`)
- `cargo test --manifest-path rust-api/Cargo.toml --locked <name-substring>` — run a single test by name substring

Python:

- `.venv/bin/ruff check app migrations tests`
- `.venv/bin/pytest` (testpaths = `tests/`)

Alembic (schema changes only, never a parallel migration system):

- `MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head`

Standard command chains and qualification entrypoints are defined in `opencode.json` (`/arima-check`, `/arima-qualify`, `/arima-review`) and `scripts/qualification/`. VS Code tasks in `arima.code-workspace` wrap the same commands plus remote `gh workflow run` dispatch for qualification.

## Database and migrations

- Do not edit a migration already applied in a shared environment; add a forward correction migration.
- Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` / `DROP COLUMN ... ON table`.
- Tenant-owned tables require tenant keys, forced RLS, tenant-aware uniqueness/FKs/indexes, and runtime-role grants.
- SQLx: `default-features=false`, no `query!`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- `scripts/db/bootstrap-roles.sql` provisions DB roles (except `arima_admin`, bootstrap-only); `scripts/db/verify-runtime-security.sql` is the runtime ACL contract.
- **Division-by-zero trap:** `verify-runtime-security.sql` uses `SELECT 1 / CASE WHEN ... THEN 1 ELSE 0 END` — if any CASE returns `0`, psql errors with "division by zero". This surfaces as a real ACL/RLS violation, not a flaky SQL bug.
- `scripts/db/grant-runtime-privileges.sql` grants the runtime role and revokes/regrants least-privilege AI role columns.

## API and routes

- `scripts/qualification/check-openapi-coverage.sh` textually matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`.
- Frontend business API calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Raw `fetch` is only for health, `/app/config.json`, and OIDC discovery/token endpoints.
- Rust outbound HTTP (JWKS, AI provider, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Dependency security: `.github/workflows/dependency-security.yml` scans `rust-api/Cargo.toml` with `cargo-deny` (`deny.toml`); advisories/licenses/bans are configured there.

## Transactions and data integrity

- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.
- Tenant context is transaction-local; never trust a tenant ID supplied by the request as authorization.
- Financial/inventory values: exact `NUMERIC`, no floating-point for money, rates, stock or payroll; explicit currency codes and rounding policies. SHA-256 hex digests are zero-padded to 64 lowercase characters (`{:02x}` per byte).

## Environment and tests

- Local credentials live in the ignored `.devcontainer/.env` — never commit it or `.env`; `scripts/dev-env-setup.sh` generates it, provisions roles, applies migrations, and runs grants/checks. Run `--generate-env-only` on the host before opening the Dev Container; `--in-container` runs inside it.
- DB-backed Rust tests fail closed when `ARIMA_DB_ADMIN_URL` / `RUST_DATABASE_URL` are missing (`rust-api/src/test_support.rs`); outbox/Redis/Python DB tests skip when their env vars are unset. `ARIMA_REQUIRE_DB_TESTS`, `ARIMA_REQUIRE_OUTBOX_TEST` and `ARIMA_REQUIRE_REDIS_TEST` turn skips into failures. A green run without the required env is not integration coverage.
- Real qualification: `scripts/qualification/run-rust-qualification.sh` or CI `arima-core-qualification.yml`.
- Do not run Docker/PostgreSQL-dependent commands when the runtime is unavailable; use CI instead.

## CI and git discipline

- CI workflow inventory: `docs/software/operations/github-actions.md`; `arima-core-qualification.yml` runs on pushes to `main`, PRs targeting `main`, merge queues, and manual dispatch; `release.yml` handles tag-driven publishing.
- End-to-end delivery: `docs/software/operations/delivery-pipeline.md`; staging deploy: `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.
- Merging requires owner approval; no force pushes; `cargo publish` is denied by `opencode.json`.
- Remote qualification: `gh workflow run arima-core-qualification.yml --ref <branch>` — dispatch only, do not wait for local results. `arima.code-workspace` has "Trigger remote qualification" and "Watch latest remote qualification" tasks.

## Ponytail skill

Allowed at `lite` or `full` only, never `ultra`. It never overrides the Non-negotiable constraints, SQLx safety, or the `#[allow(dead_code)]` rule (tested, not-yet-wired scaffolding only). Follow Ponytail-assisted changes with `/arima-review`.

## Never commit

- `.devcontainer/.env`, `.env`, `.env.*` (except `.env.example`), secrets, tokens, personal data, production dumps, build outputs (`target/`, `/target/`), `.venv/`, or generated credentials.
- The `.gitignore` covers these; do not add exceptions.
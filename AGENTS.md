# AGENTS.md — ARIMA Operations Platform

Short orientation lives in `README.md`; this file carries repo-specific quirks only. Detailed rules live in the referenced docs.

## Repo shape

- Rust is canonical: `rust-api/` is bin-only (no lib target), with two binaries: `arima-api` (`rust-api/src/main.rs`) and `outbox-worker` (`rust-api/src/bin/outbox-worker.rs`); also built by root `Dockerfile.outbox-worker`. There is no workspace root; pass `--manifest-path rust-api/Cargo.toml` to every cargo command.
- `web/` is vanilla HTML/CSS/JS, embedded via `include_str!` in `rust-api/src/main.rs` and served at `/app/`. Editing `web/` requires rebuilding the Rust API (an include_str linkage unit test asserts it).
- `app/` is the Python/FastAPI parity runtime (cutover roadmap-gated).
- `integrations/php-client/` is an independent PHP Composer package.
- PostgreSQL is authoritative; `migrations/` (Alembic) is the single schema lineage. DB roles are provisioned by `scripts/db/bootstrap-roles.sql` (except bootstrap-only `arima_admin`).
- Modular monolith only: new services, brokers, mandatory infra, frontend build systems, or alternative migration systems require an accepted architecture decision.
- Kubernetes staging is the accepted deploy platform (ADR-011, ADR-014).
- API contract: `api/openapi.yaml`. Business route literals omit `/api/v1`; `rust-api/src/main.rs` nests them under `/api/v1`. `/api/v1/me` and service routes are not business routes.
- Runtime ACL contract: `scripts/db/verify-runtime-security.sql`.
- Optional Redis: cache/coordination only; it must not own financial/inventory truth, idempotency, or durable outbox delivery. Rate limiting (ERP-XD-013) is the first wired use: gated behind `ARIMA_REDIS_URL`, fail-open on every Redis error, timeout, or invalid config.

## Commands

- Standard fail-fast chain (opencode.json `/arima-check`):
  `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check && cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings && cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features && cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api && cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker && .venv/bin/ruff check app migrations tests && .venv/bin/pytest`
- Qualification chain (opencode.json `/arima-qualify`): `bash scripts/qualification/check-openapi-coverage.sh && bash scripts/qualification/run-rust-qualification.sh && bash scripts/qualification/test-outbox-worker.sh`
- Local stack: `bash scripts/arima-rust.sh up`; stop with `bash scripts/arima-rust.sh down`. Do not run Docker/PostgreSQL-dependent commands when the runtime is unavailable; use CI instead.

## Wiring rules (common mistakes)

- Frontend business API calls go through `procurementRequest()` in `web/app.js` (Bearer token, Idempotency-Key on mutations, 12s timeout, `/api/v1` prefix). Raw `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS in auth.rs, ai_provider.rs, outbox delivery): bounded reqwest clients with explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call.
- Response envelope `trace_id` is the normalized `x-request-id`; structured JSON logging by default (`ARIMA_LOG_FORMAT=text`); `/metrics` excludes outbox metrics.
- The OpenAPI coverage script matches every `.route("...")` literal under `rust-api/src` (including tests) — do not add fake routes in test modules; use `.fallback()`.

## Tests and env

- Rust DB-backed tests panic on missing env: `ARIMA_DB_ADMIN_URL` (direct DB fixtures) and `RUST_DATABASE_URL` (handler fixtures using connect_pools). Outbox test additionally needs `ARIMA_OUTBOX_DATABASE_URL`; Redis rate-limit integration tests need `ARIMA_REDIS_TEST_URL`.
- Skips become failures with `ARIMA_REQUIRE_DB_TESTS=1`, `ARIMA_REQUIRE_OUTBOX_TEST=1`, `ARIMA_REQUIRE_REDIS_TEST=1`; a green run without them does not cover those integrations.
- Python DB tests skip without `DATABASE_URL`/`RUST_DATABASE_URL`; `ARIMA_REQUIRE_DB_TESTS=1` turns skips into failures and requires both.
- Env inventory: `docs/software/operations/environment-variables.md`.

## Change-type must-dos

- schema (`migrations/`) → new Alembic revision (single parent, tested downgrade); never edit applied revisions.
- grants/roles → update `scripts/db/grant-runtime-privileges.sql` and keep `scripts/db/verify-runtime-security.sql` green.
- `web/` assets → rebuild Rust (include_str! linkage test).
- business route → describe in `api/openapi.yaml`, run `scripts/qualification/check-openapi-coverage.sh`, add contract tests.
- money/inventory/payroll writes → Non-negotiable constraints: tenant scope, audit, immutability, exact `NUMERIC`, zero-padded SHA-256 hex digests.
- external delivery → use the outbox (never hold a DB transaction across a network call is a global wiring rule above).
- `k8s/staging/` manifests or staging workflow → path-filter catches it; update `tests/test_staging_deploy_preflight.py`; deploy only via the gated dispatch.

## Detailed rules

- `docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/agents/local-runtime.md`
- `docs/software/operations/environment-variables.md`, `docs/software/operations/redis-best-practices.md`, `docs/software/operations/delivery-pipeline.md`, `docs/software/operations/github-actions.md`
- `docs/software/architecture/transaction-boundaries.md`, `docs/software/architecture/rls-audit.md`
- `docs/software/integration/API-CONTRACT.md`
- `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`, `docs/software/operations/pre-deployment-runbook.md`
- `docs/software/operations/idempotency-retention.md`

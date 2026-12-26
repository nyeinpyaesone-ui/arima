# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions for agents working in this repo. `README.md` is orientation; `docs/agents/ENGINEERING-PLAYBOOK.md` owns lifecycle/review; `docs/agents/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json` instructions. `docs/software/user/` is end-user guidance, not engineering policy.

Keep this file stable: volatile facts (migration head, toolchain/dependency versions) are referenced or derived, never duplicated here, so routine changes don't churn the instructions.

## Execution sequence (v0.1.0)

- The maintained execution plan is `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`: phase checklist (0–6), exit gates, AI coordinator boundary, and live readiness status. Work business slices in its dependency order; a passing unit test alone does not complete a capability.
- `docs/software/operations/history/` holds retired plan snapshots (master/remaining implementation plans) — never use them as current truth.
- Ship-pipeline state lives in `.ship/` (`.ship/state.yml`, artifacts, gates). Gate fields (`gate_passed`, `commit_sha`, phase pointer) are owned by the gate script; never hand-edit them.

## Architecture at a glance

Index of the main components; each entry points to the structured doc that owns the rules.

- **Rust is canonical:** `rust-api/` (bin-only crate, `arima-api`). Rules: `docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`.
- **Outbox worker:** separate binary `rust-api/src/bin/outbox-worker.rs`, built by root `Dockerfile.outbox-worker`. Rules: `docs/software/operations/outbox-worker.md`.
- **`web/`:** vanilla HTML/CSS/JS embedded with `include_str!` and served at `/app/`. Rules: `docs/software/integration/API-CONTRACT.md`.
- **`app/`:** Python/FastAPI parity runtime (cutover roadmap-gated). Rules: `docs/agents/DEVELOPER-GUIDE.md`.
- **`integrations/php-client/`:** independent PHP Composer package. Rules: `docs/software/architecture/repository-structure.md`.
- **PostgreSQL is authoritative:** Alembic `migrations/` is the single schema lineage. Rules: `docs/agents/DEVELOPER-GUIDE.md`, `docs/software/operations/pre-deployment-runbook.md`.
- **Database roles:** provisioned by `scripts/db/bootstrap-roles.sql` (except `arima_admin`, bootstrap-only). Rules: `docs/software/operations/environment-variables.md`, `docs/agents/local-runtime.md`.
- **Modular monolith only.** Rules: `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **Kubernetes staging is the accepted deploy platform** (ADR-011, ADR-014). Rules: `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.
- **API contract:** `api/openapi.yaml`; business routes are nested under `/api/v1` by the Rust router in `rust-api/src/main.rs`. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **Runtime ACL contract:** `scripts/db/verify-runtime-security.sql`. Rules: `docs/software/architecture/rls-audit.md`, `docs/software/architecture/transaction-boundaries.md`.

## Data fetching

- Frontend business API calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` is only for health, `/app/config.json`, and OIDC discovery/token endpoints.
- Rust outbound HTTP (JWKS in `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`. Keep that pattern for any new client.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery. Rules: `docs/software/architecture/transaction-boundaries.md` (core rules 3 and 8).

## Commands

Commands are defined in `opencode.json` (`/arima-check`, `/arima-qualify`, `/arima-review`) and documented in `docs/agents/DEVELOPER-GUIDE.md`.

## Local stack and routing

Local stack, ports, volumes and runner commands: `docs/agents/local-runtime.md`. Env contracts: `docs/software/operations/environment-variables.md`.

## Environment and tests

- Env contract: `docs/software/operations/environment-variables.md`. Rust/Python test env requirements and skip/require semantics: `docs/agents/DEVELOPER-GUIDE.md`.
- DB-backed Rust tests fail closed (panic, not skipped) when `ARIMA_DB_ADMIN_URL` / `RUST_DATABASE_URL` are missing (`rust-api/src/test_support.rs`). Real DB qualification: `scripts/qualification/run-rust-qualification.sh` (`RUST_DATABASE_URL` as `arima_runtime`; outbox path also needs `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`) or CI `arima-core-qualification.yml`. Devcontainer exports `ARIMA_REQUIRE_DB_TESTS=1`.
- Pytest DB-integration tests skip without DB env / `ARIMA_REQUIRE_DB_TESTS` (`tests/conftest.py`); report skipped DB tests separately from passes.

## CI and git discipline

CI workflow inventory: `docs/software/operations/github-actions.md`. End-to-end delivery procedure (dev → qualify → release → staging; production gated on phase 7 provisioning): `docs/software/operations/delivery-pipeline.md`. Process rules: `docs/agents/ENGINEERING-PLAYBOOK.md` (§13 CI/CD, §14 Release management). Staging deploy: `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

## Non-negotiable constraints

Financial/inventory writes, tenant scope, audit, immutability, transaction-local tenant context, at-least-once outbox delivery, exact `NUMERIC`, and zero-padded SHA-256 hex digests. Rules: `docs/agents/ENGINEERING-PLAYBOOK.md` §2/§8 and `docs/agents/CODING-STANDARDS.md`.

## Ponytail skill

Allowed at `lite` or `full` only, never `ultra`. It never overrides the Non-negotiable constraints, SQLx safety, or the `#[allow(dead_code)]` rule (tested, not-yet-wired scaffolding only). Follow Ponytail-assisted changes with `/arima-review`.

## Key references

- `docs/agents/CODING-STANDARDS.md`
- `docs/agents/ENGINEERING-PLAYBOOK.md`
- `docs/agents/DEVELOPER-GUIDE.md`
- `docs/agents/local-runtime.md`
- `docs/software/architecture/ARIMA-TARGET-ARCHITECTURE.md`
- `docs/software/architecture/rls-audit.md`
- `docs/software/architecture/transaction-boundaries.md`
- `docs/software/operations/environment-variables.md`
- `docs/software/operations/redis-best-practices.md`
- `docs/software/operations/outbox-worker.md`
- `docs/software/operations/KUBERNETES-STAGING-PLAN.md`
- `docs/software/operations/pre-deployment-runbook.md`
- `docs/software/integration/API-CONTRACT.md`
- `docs/software/operations/github-actions.md`
- `docs/software/operations/idempotency-retention.md`

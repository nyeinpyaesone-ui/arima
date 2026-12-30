# AGENTS.md — ARIMA Operations Platform

Compact, high-signal instructions for agents working in this repo. `README.md` is orientation; `docs/agents/` owns engineering policy; `docs/software/user/` is end-user guidance. Keep this file stable: volatile facts (toolchain versions, migration head) are referenced, not duplicated, so routine changes don't churn it.

## Source-of-truth order

- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` owns enterprise domain scope and requirements; `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` owns MVP scope, implementation order, status, blockers and acceptance evidence.
- `docs/software/architecture/` and its ADRs own technical boundaries and approved decisions.
- This file indexes repository rules; `docs/agents/ENGINEERING-PLAYBOOK.md` and `docs/agents/CODING-STANDARDS.md` own engineering execution and review policy.
- `README.md` is orientation only. Historical audits, `.ship/` snapshots and release-evidence records do not override current source documents or qualify a newer commit.

## Current state

- MVP v0.1.0 scope: procurement (suppliers, purchase orders, approvals, goods receipts, returns, invoice matching); inventory (stock movements, reservations, transfers, adjustments, reconciliation); sales & fulfillment (customers, sales orders, shipments, returns); POS & payments (sessions, tenders, cash movements, settlement, reconciliation); finance & treasury (invoices, receipts, supplier payments, journal posting, bank reconciliation, reporting); platform controls (tenant isolation, role-based access, audit history, idempotency, API contracts, durable integration events).
- The browser preview is dependency-free and served at `/app/`; `web/` is vanilla HTML/CSS/JS (not a separate React/Vite frontend). Some dashboard values and other screens remain illustrative fixtures.
- The preview uses a user-supplied OIDC access token held in page memory; there is no production-grade login and session lifecycle.
- A readiness check confirms API/database availability, not authentication or business-workflow qualification.

## Canonical stack (modular monolith)

- `rust-api/` — bin-only Axum crate `arima-api` (`publish = false`). Canonical backend. `rust-api/src/bin/outbox-worker.rs` is a separate binary built by root `Dockerfile.outbox-worker`.
- `app/` — Python/FastAPI parity runtime, cutover roadmap-gated.
- `web/` — vanilla HTML/CSS/JS (not a separate React/Vite frontend), embedded with `include_str!`, served at `/app/`.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.
- Redis is optional, cache/coordination-only and non-authoritative (see `docs/software/operations/redis-best-practices.md`); it must not own financial or inventory truth, idempotency or durable outbox delivery.
- **API contract:** `api/openapi.yaml`. Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `rust-api/src/main.rs`; `/api/v1/me` and service routes (`/`, `/health/*`, `/app/*`, `/metrics`, `/robots.txt`) are top-level. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **AI boundary is app-layer only:** allowlisted read-only tool calls (fixed arg schema, permission-checked, tenant-scoped); no MCP endpoint wired. The only allowlisted tool is `procurement.search_suppliers` (`procurement.suppliers.read`); `rust-api/src/ai_tools.rs` MCP scaffolding is not wired. Tool reads use the separate `arima_ai` pool when `ARIMA_DB_AI_URL` is set (`rust-api/src/main.rs`), otherwise the main application pool; tenant context stays transaction-local on either connection. Keep `#[allow(dead_code)]` markers and tests on not-yet-wired scaffolding until an endpoint calls them.
- **Handler database guard:** start handlers with `domain::require_database(&state)` (cloned pool or contract `503 "database unavailable"`) instead of matching `state.database` locally.
- **Idempotency claims:** validate the header with `domain::require_idempotency_key(&headers, detail)` (wraps `domain::idempotency_key`; trimmed 8..=200 bytes per `api/openapi.yaml`; keep the route's existing `"Idempotency-Key required"`/`"valid Idempotency-Key required"` detail), then claim with `domain::claim_idempotency_or_replay(&mut tx, tenant_id, key, &request)` — it maps claim failures to `"idempotency conflict"` and returns the new id or the replay `Response`. Never use `let-else` with `unreachable!()` for an idempotency outcome; handlers use explicit `match` branches, `finance_ops.rs` internal helpers use `domain::claim_idempotency`, and `ai_agent.rs` matches `IdempotencyResult::{New, Replay}` directly.
- **Route registration is once-only:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

Prerequisites: Git; Docker Engine with Compose v2 or Podman with a Compose provider; Rust toolchain pinned in `rust-toolchain.toml` (rustfmt + clippy); Python version pinned in `.python-version`; VS Code Dev Containers or Codespaces (optional).

All commands run from the repo root. The Dev Container stacks app-1/app-2/nginx behind PostgreSQL 17; `.devcontainer/.env` is gitignored and created by `scripts/dev-env-setup.sh --generate-env-only` on the host before the container starts (`--generate-env-only` refuses to run inside the container). The Dev Container sets `ARIMA_REQUIRE_DB_TESTS=1` and runs `scripts/dev-env-setup.sh --in-container` at post-create.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. `build`, `check`, `run`, and `logs` execute via `compose exec` and need the stack already up; `setup`, `start`, and `up` bring it up themselves. DB-backed `cargo test` fails closed when required DB env is missing: `RUST_DATABASE_URL` for readiness/handler tests, `ARIMA_DB_ADMIN_URL` for direct-DB fixtures, `ARIMA_OUTBOX_DATABASE_URL` for outbox tests. Pytest DB tests skip without `DATABASE_URL` / `RUST_DATABASE_URL`; `ARIMA_REQUIRE_DB_TESTS=1` (requires both) / `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures. Qualification: `scripts/qualification/run-rust-qualification.sh` (needs `RUST_DATABASE_URL` as `arima_runtime`) and `scripts/qualification/test-outbox-worker.sh` (needs `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`).

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, regenerate with `--generate-env-only`); do not remove the `arima-postgres-data` volume (destroys local DB state). If the persisted volume exists but `.devcontainer/.env` is missing, setup fails closed — restore the matching credential file instead of generating new credentials.

**Remote-only execution (SSH):** when instructed not to run locally, or when local Docker/PostgreSQL is unavailable, run builds, tests, and qualification in a remote checkout over SSH. In this workspace `railway sandbox ssh --id <sandbox-id> -- '<command>'` is available; prefer it over `railway sandbox exec` for long commands because exec streams can drop. Verify the remote checkout's branch and commit (`git log -1`) before trusting results, keep remote credentials in a private remote env file rather than command arguments, and do not set up local PostgreSQL/Docker. Observing a skipped DB test or an unobserved remote output is not a passing result.

## Testing & quality

Standard fail-fast chain from the repo root (same as `/arima-check`):

```
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check && \
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings && \
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features && \
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api && \
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker && \
.venv/bin/ruff check app migrations tests && .venv/bin/pytest
```

- `cargo test` is DB-backed (see prerequisites above); skips are not integration coverage.
- `.venv/bin/ruff check app migrations tests` and `.venv/bin/pytest` (`testpaths = ["tests"]`, `pythonpath = ["."]`, ruff line-length 100).
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`. It checks method+path coverage only, not schemas.

`cargo test` / `cargo clippy` require `--locked`. The crate is bin-only: not-yet-wired public scaffolding needs `#[allow(dead_code)]` plus tests. Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`). The outbox worker is a separate binary — build it with `--release --bin outbox-worker`.

**Change-type gotchas:**

- `web/` assets are embedded with `include_str!`; rebuild/retest Rust after editing `web/` (a unit test asserts linkage).
- Schema change: add a new Alembic revision (single parent, tested downgrade); never edit applied migrations. Export `ARIMA_DB_RUNTIME_USER` when migrating — migrations `0020`, `0027`, and `0029` fail closed without it.
- Grants/roles/SECURITY DEFINER changes: update `scripts/db/grant-runtime-privileges.sql` and keep `scripts/db/verify-runtime-security.sql` green (`tests/test_tenant_rls.py`).

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` defines `/arima-check`, `/arima-qualify`, `/arima-review` and loads `docs/agents/CODING-STANDARDS.md` as instructions. Permissions: `git push *` = ask (agent cannot push without user), `cargo publish *` = deny. `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask.

## Dev workflow

There is no `cargo dev` alias. The canonical dev flow is:

- `bash scripts/arima-rust.sh up` — setup, build release binaries, start both API instances behind Nginx (`127.0.0.1:8080/app/`).
- `bash scripts/arima-rust.sh run` — start a foreground Rust API process in app-1 (`cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api`).
- `bash scripts/arima-rust.sh check` — run `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test` (DB-backed; needs `RUST_DATABASE_URL`).
- Individual dev inside the sandbox: `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api` then run `./rust-api/target/release/arima-api`; or use `railway sandbox ssh --id <id> --` for remote builds.
- Do **not** run `cargo test` or qualification locally without a running PostgreSQL (`RUST_DATABASE_URL`); these are CI-only.
- Nginx listens on `127.0.0.1:8080` and proxies to `app-1:8000` and `app-2:8000`; health checks at `/health/live` and `/health/ready`.
- Editing `web/` requires a Rust rebuild/retest because assets are embedded with `include_str!` (a unit test asserts linkage).

## ERP backend gaps (unimplemented / partial per roadmap)

The roadmap tracks 10 business phases; many capabilities have source code + integration tests but **not** exact-head CI qualification. Code presence alone does not complete a capability (roadmap rule). Gaps grouped by phase:

### Phase 4 — POS, payments, daily closing and finance reconciliation [partial]
- [ ] Full POS session opening, registers, sales, tender lifecycle, shift close (only `pos_close.rs` cash-only manual acceptance verified; non-cash tenders return `409` unless provider settlement exists)
- [ ] Customer receipts, supplier payments, allocations, AP/AR aging, credit notes, approval controls (routes documented in API-CONTRACT but Rust implementation not verified)
- [ ] Integrate POS sales, tax, payment fees, refunds and inventory COGS into GL only after account mapping and valuation policy approved
- [ ] Enforce balanced journals, posted-document immutability, period close and subledger-to-GL reconciliation (immutability tests exist but full reconciliation not verified)

### Phase 5 — Durable integration and recovery [verified source, CI blocked]
- [ ] Exact-head worker/API image builds, read-only container smoke, security scans and worker ACL/recovery tests (blocked by missing Docker/Postgres; runs on GitHub-hosted CI)
- [ ] Qualify receiver-side idempotency, webhook signature validation, replay protection, crash/restart and multi-worker behavior in isolated staging (staging not provisioned — phase 7 blocked)
- [ ] Add operational alert thresholds and incident runbooks (dead-letter requeue script exists; full automated replay/reconciliation open)

### Phase 6 — Staging and release qualification [scripts exist, not run on this head]
- [ ] Run end-to-end workflows across all business slices (requires PostgreSQL and CI)
- [ ] Establish production-relevant telemetry, audit review, security tests and load baselines (not implemented)
- [ ] Provision isolated staging (blocked — phase 7 awaiting owner inputs `.ship/state.yml`)
- [ ] Rehearse backup/restore, migration rollback/forward-recovery, worker recovery and application rollback (`scripts/qualification/postgres-recovery-smoke.sh` exists but requires PostgreSQL)
- [ ] Obtain independent security, domain and accounting approval (not obtained)

### Scoped AI coordinator [bounded implementation]
- [x] Configurable OpenAI-compatible/Ollama provider adapter with bounded timeout, redirect suppression and response-size limit
- [x] Tenant-scoped run persistence, RBAC permissions, RLS, audit events and idempotent run creation
- [x] Generated business proposals marked `PENDING_REVIEW` and `NOT_EXECUTED`; explicit operation allowlist
- [x] One real read-only tool: `procurement.search_suppliers` guarded by supplier-read permission and tenant context; audit on successful/denied calls
- [x] Stale PROCESSING-run/idempotency recovery for process termination (source test exists; exact-head qualification tracked separately)
- [ ] Further read-only ERP context tools (each must have fixed schema, explicit permission, tenant-scoped SQL/API boundary)
- [ ] Connect approved proposals to existing ERP draft endpoints and approval workflows; model must not call posting/payment/stock/journal APIs directly
- [ ] Disposable-PostgreSQL RLS-negative, idempotency, audit, provider timeout/failure and browser E2E tests
- [ ] Operator configuration and secret management for selected provider/model (do not commit API keys or add mandatory Ollama to production stack)

**Roadmap rule:** code presence + unit tests ≠ qualification. Exact-head CI (`arima-core-qualification.yml`) per commit head is the gate. All items above require CI qualification on the exact PR head to be considered "done."

## CI

Qualification CI runs on GitHub-hosted `ubuntu-24.04` with digest-pinned Postgres:17 + Redis:7.4 service containers. Main workflow: `.github/workflows/arima-core-qualification.yml`; full inventory: `docs/software/operations/github-actions.md`; delivery procedure: `docs/software/operations/delivery-pipeline.md`. Its PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI. Staging deploy target is Kubernetes (ADR-011, ADR-014); `.ship/` owns gate state — never hand-edit gate fields. `rust-clippy.yml` is a template SARIF workflow, not a gate (it runs `cargo clippy` against `rust-api/Cargo.toml`, but upload-only SARIF with `continue-on-error` means the run never fails) — never cite it as qualification evidence. Pin third-party actions to full commit SHAs; keep workflow permissions least-privilege; no `pull_request_target`.

## Git discipline

- Multiple sessions may share this repo via worktrees: run `git worktree list` and `git status` before committing, and do your work in your own worktree (`git worktree add`) — do not switch the shared checkout's branch or commit into a tree dirtied by another session.
- The commit hook runs a gitleaks scan of the staged diff (`.pre-commit-config.yaml`); never bypass it with `--no-verify` — the CI secret-scan job (`secret-scan.yml`, full history) is the enforced backstop.
- `git push *` and `gh pr merge *` prompt for approval (`opencode.json` permissions); approval is per action, not blanket.
- Merge only an exact head with green required CI: first update the PR branch with the latest target branch, resolve conflicts, re-verify, and push — green checks on a superseded head do not qualify the merge.
- Workspace tasks/check commands do not verify HEAD matches origin; push first or confirm `git rev-list --count origin/main..<branch>` before treating a run as qualification evidence.

## Known traps

- Error envelope `trace_id` is the normalized `x-request-id`; there is no W3C `traceparent` or OpenTelemetry export. Structured JSON logging defaults on (`ARIMA_LOG_FORMAT=text` opts out).
- `/metrics` excludes outbox metrics (the worker logs them); the API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (no scheduler; runtime role has no `DELETE` on `idempotency_keys`). Dead-letter replay is `scripts/operations/requeue-outbox-dead-letter.sh`.
- Do not treat skipped DB/outbox tests, route-to-OpenAPI path coverage, or template workflows as evidence of schema conformance, integration behavior, or qualification.
- A successful build, health check, migration or deployment does not by itself qualify an ERP business lifecycle.
- Qualification evidence must apply to the exact commit being reviewed; an earlier green run does not qualify a later commit.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

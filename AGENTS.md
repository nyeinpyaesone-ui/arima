# AGENTS.md — ARIMA Operations Platform

Compact, high-signal instructions for agents working in this repo. `README.md` is orientation; `docs/agents/` owns engineering policy; `docs/software/user/` is end-user guidance. Keep this file stable: volatile facts (toolchain versions, migration head) are referenced, not duplicated, so routine changes don't churn it.

## Source-of-truth order

- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` owns enterprise domain scope and requirements; `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` owns MVP scope, implementation order, status, blockers and acceptance evidence.
- `docs/software/architecture/` and its ADRs own technical boundaries and approved decisions.
- This file indexes repository rules; `docs/agents/ENGINEERING-PLAYBOOK.md` and `docs/agents/CODING-STANDARDS.md` own engineering execution and review policy.
- `README.md` is orientation only. Historical audits, `.ship/` snapshots and release-evidence records do not override current source documents or qualify a newer commit.

## Canonical stack (modular monolith)

- `rust-api/` — bin-only Axum crate `arima-api` (`publish = false`). Canonical backend. `rust-api/src/bin/outbox-worker.rs` is a separate binary built by root `Dockerfile.outbox-worker`.
- `app/` — Python/FastAPI parity runtime, cutover roadmap-gated.
- Production on Railway still runs the Python compatibility runtime from the root `Dockerfile`; Rust images are `rust-api/Dockerfile` and `Dockerfile.outbox-worker`. Do not switch production or the root `Dockerfile` to Rust before the roadmap cutover gates.
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!`, served at `/app/`.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.
- Redis is optional and non-authoritative (cache/coordination only; see `docs/software/operations/redis-best-practices.md`); never financial/inventory truth, idempotency or durable outbox delivery.
- **API contract:** `api/openapi.yaml`. Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `rust-api/src/main.rs`; `/api/v1/me` and service routes (`/`, `/health/*`, `/app/*`, `/metrics`, `/robots.txt`) are top-level. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **AI planner runs in Rust:** `rust-api/src/ai_agent.rs` exposes `/api/v1/ai/agent/runs` (GET/POST) and `/api/v1/ai/agent/runs/{run_id}` (GET); model output is untrusted and proposals stay unexecuted. The only allowlisted tool is `procurement.search_suppliers` (`procurement.suppliers.read`), executed by `ai_tools::execute_read_tool` with fixed arg schema, permission check, tenant-scoped transaction and audit. No MCP endpoint is wired: `ToolAuditContext::mcp_tool_call`, `can_use_tool` and `tool_descriptors` in `ai_tools.rs` are `#[allow(dead_code)]` scaffolding — keep markers and tests until a surface calls them. Tool reads use the separate `arima_ai` pool when `ARIMA_DB_AI_URL` is set (`rust-api/src/main.rs`), otherwise the main application pool; tenant context stays transaction-local on either connection.
- **Handler database guard:** start handlers with `domain::require_database(&state)` (cloned pool or contract `503 "database unavailable"`) instead of matching `state.database` locally.
- **Idempotency claims:** validate the header with `domain::require_idempotency_key(&headers, detail)` (wraps `domain::idempotency_key`; trimmed 8..=200 bytes per `api/openapi.yaml`; keep the route's existing `"Idempotency-Key required"`/`"valid Idempotency-Key required"` detail), then claim with `domain::claim_idempotency_or_replay(&mut tx, tenant_id, key, &request)` — it maps claim failures to `"idempotency conflict"` and returns the new id or the replay `Response`. Never use `let-else` with `unreachable!()` for an idempotency outcome; handlers use explicit `match` branches, `finance_ops.rs` internal helpers use `domain::claim_idempotency`, and `ai_agent.rs` matches `IdempotencyResult::{New, Replay}` directly.
- **Route registration is once-only:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

All commands run from the repo root. The Dev Container stacks app-1/app-2/nginx behind PostgreSQL 17; `.devcontainer/.env` is gitignored and created by `scripts/dev-env-setup.sh --generate-env-only` on the host before the container starts (`--generate-env-only` refuses to run inside the container). The Dev Container sets `ARIMA_REQUIRE_DB_TESTS=1` and runs `scripts/dev-env-setup.sh --in-container` at post-create.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. `build`, `check`, `run`, and `logs` execute via `compose exec` and need the stack already up; `setup`, `start`, and `up` bring it up themselves. DB-backed `cargo test` needs `RUST_DATABASE_URL` (or `DATABASE_URL`), `ARIMA_DB_ADMIN_URL` for direct-DB fixtures, and `ARIMA_OUTBOX_DATABASE_URL` for the outbox integration test; handler/fixture tests panic without their env, while the outbox test skips unless `ARIMA_REQUIRE_OUTBOX_TEST=1` (which makes missing env fail). Python DB tests skip without `DATABASE_URL` / `RUST_DATABASE_URL`; `ARIMA_REQUIRE_DB_TESTS=1` requires both and forbids skipping. Run pytest with `DATABASE_URL` on the admin connection (CI and `scripts/dev-env-setup.sh` do this) — `tests/test_tenant_rls.py` creates/drops roles and seeds tenants through the `sync_engine` fixture, so a runtime-role `DATABASE_URL` fails with `permission denied to create role` (the Dev Container compose env supplies the runtime role, so override it by hand). Qualification entrypoints live in `scripts/qualification/`: `run-rust-qualification.sh` requires `RUST_DATABASE_URL` as the non-superuser non-BYPASSRLS `arima_runtime` role and, when `ARIMA_REQUIRE_OUTBOX_TEST=1`, requires the outbox integration test to pass; `test-outbox-worker.sh` requires `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`.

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
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`. It checks method+path coverage only, not schemas. `python3 scripts/qualification/validate-openapi.py` is the CI schema/contract check.
- CI gates the Python suite with `scripts/qualification/verify-pytest-results.py --junitxml <file> --forbid-skipped --require <nodeid>...` (critical finance/inventory/RLS/OpenAPI/migration tests listed in `arima-core-qualification.yml`); a plain green pytest run is not equivalent evidence.

`cargo test` / `cargo clippy` require `--locked`. The crate is bin-only: not-yet-wired public scaffolding needs `#[allow(dead_code)]` plus tests. Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`). The outbox worker is a separate binary — build it with `--release --bin outbox-worker`.

**Change-type gotchas:**

- `web/` assets are embedded with `include_str!` and `api/openapi.yaml` is embedded under `#[cfg(test)]` in `contract.rs`; rebuild/retest Rust after editing either (unit tests assert linkage/content).
- Schema change: add a new Alembic revision (single parent, tested downgrade); never edit applied migrations. Keep revision ids ≤32 characters (`alembic_version.version_num` is `varchar(32)`; longer ids fail at upgrade stamping). Export `ARIMA_DB_RUNTIME_USER` when migrating — migrations `0020`, `0027`, and `0029` fail closed without it. Also update `tests/test_migration_lineage.py`, which asserts the single head and explicit parent chain and is required by CI.
- Grants/roles/SECURITY DEFINER changes: update `scripts/db/grant-runtime-privileges.sql` and keep `scripts/db/verify-runtime-security.sql` green (`tests/test_tenant_rls.py`).

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` defines `/arima-check`, `/arima-qualify`, `/arima-review` (delegates to the read-only `arima-reviewer` subagent) and loads `docs/agents/CODING-STANDARDS.md` as instructions. Permissions: `git push *` = ask (agent cannot push without user), `cargo publish *` = deny. `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask.

## CI

Qualification CI runs on GitHub-hosted `ubuntu-24.04` with digest-pinned Postgres:17 + Redis:7.4 service containers. Main workflow: `.github/workflows/arima-core-qualification.yml`; full inventory: `docs/software/operations/github-actions.md`; delivery procedure: `docs/software/operations/delivery-pipeline.md`. Its PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI. Staging deploy target is Kubernetes (ADR-011, ADR-014); `.ship/` owns gate state — never hand-edit gate fields. `rust-clippy.yml` is a template SARIF workflow, not a gate (it runs `cargo clippy` against `rust-api/Cargo.toml`, but upload-only SARIF with `continue-on-error` means the run never fails) — never cite it as qualification evidence. `claude-code-review.yml` is opt-in via repository variable `CLAUDE_CODE_REVIEW_ENABLED`; without the Claude GitHub App installed the action fails 401 — it is not a qualification gate. Pin third-party actions to full commit SHAs; keep workflow permissions least-privilege; no `pull_request_target`.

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
- Open verified finding in the Python parity runtime (`audits/verified.md`): `app/auth.py` `load_jwks(..., force_refresh=True)` on an unknown `kid` has no refresh cooldown, so crafted tokens can force outbound discovery/JWKS calls; do not copy that pattern into Rust or assume Python auth is DoS-hardened.
- Do not treat skipped DB/outbox tests, route-to-OpenAPI path coverage, or template workflows as evidence of schema conformance, integration behavior, or qualification.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

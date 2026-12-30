# AGENTS.md — ARIMA Operations Platform

Compact, high-signal instructions for OpenCode sessions in this repo. `README.md` is orientation; `docs/agents/` owns engineering policy; `docs/software/user/` is end-user guidance. Historical audits, `.ship/` snapshots and release-evidence records do not override current source documents or qualify a newer commit.

## Source-of-truth order

- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` owns enterprise domain scope and requirements; `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` owns MVP scope, implementation order, status, blockers and acceptance evidence.
- `docs/software/architecture/` and its ADRs own technical boundaries and approved decisions.
- `docs/agents/ENGINEERING-PLAYBOOK.md` and `docs/agents/CODING-STANDARDS.md` own engineering execution and review policy.
- `README.md` is orientation only.

## Canonical stack (modular monolith)

- `rust-api/` — bin-only Axum crate `arima-api` (`publish = false`, edition 2024). Canonical backend. `rust-api/src/bin/outbox-worker.rs` is a separate binary built by root `Dockerfile.outbox-worker`.
- `app/` — Python/FastAPI parity runtime, cutover roadmap-gated. Production on Railway runs the Python compatibility runtime from the root `Dockerfile`; Rust images are `rust-api/Dockerfile` and `Dockerfile.outbox-worker`. Do not switch production or the root `Dockerfile` to Rust before the roadmap cutover gates.
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!`, served at `/app/`. Rebuild/retest Rust after editing `web/` (a unit test asserts linkage).
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.
- **API contract:** `api/openapi.yaml`. Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `rust-api/src/main.rs`; `/api/v1/me` and service routes (`/`, `/health/*`, `/app/*`, `/metrics`, `/robots.txt`) are top-level. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **AI boundary is app-layer only:** allowlisted read-only tool calls (fixed arg schema, permission-checked, tenant-scoped); no MCP endpoint wired. The only allowlisted tool is `procurement.search_suppliers` (`procurement.suppliers.read`); `rust-api/src/ai_tools.rs` MCP scaffolding is not wired. Tool reads use the separate `arima_ai` pool when `ARIMA_DB_AI_URL` is set (`rust-api/src/main.rs`), otherwise the main application pool; tenant context stays transaction-local on either connection. Keep `#[allow(dead_code)]` markers and tests on not-yet-wired scaffolding until an endpoint calls them.
- **Handler database guard:** start handlers with `domain::require_database(&state)` (cloned pool or contract `503 "database unavailable"`) instead of matching `state.database` locally.
- **Idempotency claims:** validate the header with `domain::require_idempotency_key(&headers, detail)` (wraps `domain::idempotency_key`; trimmed 8..=200 bytes per `api/openapi.yaml`; keep the route's existing `"Idempotency-Key required"`/`"valid Idempotency-Key required"` detail), then claim with `domain::claim_idempotency_or_replay(&mut tx, tenant_id, key, &request)` — it maps claim failures to `"idempotency conflict"` and returns the new id or the replay `Response`. Never use `let-else` with `unreachable!()` for an idempotency outcome; handlers use explicit `match` branches, `finance_ops.rs` internal helpers use `domain::claim_idempotency`, and `ai_agent.rs` matches `IdempotencyResult::{New, Replay}` directly.
- **Route registration is once-only:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

Toolchain: Rust `1.100.1` (`rust-toolchain.toml`, components `rustfmt` + `clippy`), Python `3.12.16` (`.python-version`). All commands run from the repo root. `rust-api/Cargo.lock` is committed; all Cargo build/test/qualification paths use `--locked`.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. `build`, `check`, `run`, and `logs` execute via `compose exec` and need the stack already up; `setup`, `start`, and `up` bring it up themselves. DB-backed `cargo test` fails closed when required DB env is missing: `RUST_DATABASE_URL` for readiness/handler tests, `ARIMA_DB_ADMIN_URL` for direct-DB fixtures, `ARIMA_OUTBOX_DATABASE_URL` for outbox tests. Pytest DB tests skip without `DATABASE_URL` / `RUST_DATABASE_URL`; `ARIMA_REQUIRE_DB_TESTS=1` (requires both) / `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures. Qualification: `scripts/qualification/run-rust-qualification.sh` (needs `RUST_DATABASE_URL` as `arima_runtime`) and `scripts/qualification/test-outbox-worker.sh` (needs `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`).

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman` (outside the Dev Container). Redis is an opt-in loopback profile: `scripts/arima-rust.sh redis-up|redis-check|redis-down`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, generated on the host by `scripts/dev-env-setup.sh --generate-env-only`, which refuses to run inside the container); do not remove the `arima-postgres-data` volume (destroys local DB state). If the persisted volume exists but `.devcontainer/.env` is missing, setup fails closed — restore the matching credential file instead of generating new credentials. `.devcontainer/devcontainer.json` invokes `--generate-env-only` as `initializeCommand` and `--in-container` as `postCreateCommand`, and sets `ARIMA_REQUIRE_DB_TESTS=1` and `ARIMA_CONTAINER_RUNTIME=docker`.

**Rebasing local dev environment:** use `scripts/dev-env-rebase.sh` after pulling upstream changes to detect new required env vars, toolchain version changes, new migrations, or compose service changes. Run with `--dry-run` to preview.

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

- `cargo test` is DB-backed; skips are not integration coverage.
- `.venv/bin/ruff check app migrations tests` and `.venv/bin/pytest` (`testpaths = ["tests"]`, `pythonpath = ["."]`, ruff line-length 100).
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`. It checks method+path coverage only, not schemas.
- Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`). The outbox worker is a separate binary — build it with `--release --bin outbox-worker`.
- `cargo clippy -D warnings` fails on unused `pub` items because the crate is bin-only — not-yet-wired public scaffolding needs targeted `#[allow(dead_code)]` plus tests.

**Change-type gotchas:**

- `web/` assets are embedded with `include_str!`; rebuild/retest Rust after editing `web/` (a unit test asserts linkage).
- Schema change: add a new Alembic revision (single parent, tested downgrade); never edit applied migrations. Export `ARIMA_DB_RUNTIME_USER` when migrating — migrations `0020`, `0027`, and `0029` fail closed without it.
- Grants/roles/SECURITY DEFINER changes: update `scripts/db/grant-runtime-privileges.sql` and keep `scripts/db/verify-runtime-security.sql` green (`tests/test_tenant_rls.py`).
- Version bumps must update `rust-api/Cargo.toml` and `api/openapi.yaml` `info.version` together — `scripts/ci/verify-release-metadata.sh` runs as a pre-commit hook and CI gate.

## Remote-only execution (SSH)

When instructed not to run locally, or when local Docker/PostgreSQL is unavailable, run builds, tests, and qualification in a remote checkout over SSH. In this workspace `railway sandbox ssh --id <sandbox-id> -- '<command>'` is available; prefer it over `railway sandbox exec` for long commands because exec streams can drop. Verify the remote checkout's branch and commit (`git log -1`) before trusting results, keep remote credentials in a private remote env file rather than command arguments, and do not set up local PostgreSQL/Docker. Observing a skipped DB test or an unobserved remote output is not a passing result.

## Key API endpoints

- **Outbox dead-letter replay:** `POST /api/v1/integrations/outbox/dead-letters/{event_id}/replay` — requeue a dead-lettered event; supports `dry_run=true` query param and optional `reason` body field; requires `Idempotency-Key` header for actual replays.
- **Finance aging reports:** `GET /api/v1/finance/reports/receivables-aging` and `GET /api/v1/finance/reports/payables-aging` — optimized with single aggregation CTE using non-correlated `GROUP BY` subqueries instead of `LEFT JOIN LATERAL` for better query performance.
- **Trial balance:** `GET /api/v1/accounting/reports/trial-balance` — supports `limit` and `offset` pagination params.

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` loads `docs/agents/CODING-STANDARDS.md` as instructions, defines `/arima-check`, `/arima-qualify`, `/arima-review`, and sets permissions: `cargo publish *` = deny; `git push *`, `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask (per-action approval, not blanket).

## CI

Qualification CI runs on GitHub-hosted `ubuntu-24.04` with digest-pinned Postgres:17 + Redis:7.4 service containers. Main workflow: `.github/workflows/arima-core-qualification.yml`; full inventory: `docs/software/operations/github-actions.md`; delivery procedure: `docs/software/operations/delivery-pipeline.md`. Its PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI. Staging deploy target is Kubernetes (ADR-011, ADR-014); `.ship/` owns gate state — never hand-edit gate fields. `rust-clippy.yml` is a template SARIF workflow, not a gate (it runs `cargo clippy` against `rust-api/Cargo.toml`, but upload-only SARIF with `continue-on-error` means the run never fails) — never cite it as qualification evidence. Pin third-party actions to full commit SHAs; keep workflow permissions least-privilege; no `pull_request_target`.

## Git discipline

- Multiple sessions may share this repo via worktrees: run `git worktree list` and `git status` before committing, and do your work in your own worktree (`git worktree add`) — do not switch the shared checkout's branch or commit into a tree dirtied by another session.
- The commit hook runs a gitleaks scan of the staged diff (`.pre-commit-config.yaml`); never bypass it with `--no-verify` — the CI secret-scan job (`secret-scan.yml`, full history) is the enforced backstop.
- Merge only an exact head with green required CI: first update the PR branch with the latest target branch, resolve conflicts, re-verify, and push — green checks on a superseded head do not qualify the merge.
- Workspace tasks/check commands do not verify HEAD matches origin; push first or confirm `git rev-list --count origin/main..<branch>` before treating a run as qualification evidence.

## Known traps

- Error envelope `trace_id` is the normalized `x-request-id`; there is no W3C `traceparent` or OpenTelemetry export. Structured JSON logging defaults on (`ARIMA_LOG_FORMAT=text` opts out).
- `/metrics` excludes outbox metrics (the worker logs them); the API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (no scheduler; runtime role has no `DELETE` on `idempotency_keys`). Dead-letter replay is `scripts/operations/requeue-outbox-dead-letter.sh`.
- Do not treat skipped DB/outbox tests, route-to-OpenAPI path coverage, or template workflows as evidence of schema conformance, integration behavior, or qualification.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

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
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!`, served at `/app/`.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.
- **API contract:** `api/openapi.yaml`. Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `rust-api/src/main.rs`; `/api/v1/me` and service routes (`/`, `/health/*`, `/app/*`, `/metrics`, `/robots.txt`) are top-level. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **AI boundary is app-layer only:** allowlisted read-only tool calls (fixed arg schema, permission-checked, tenant-scoped); no MCP endpoint wired. Tool reads use the separate `arima_ai` pool when `ARIMA_DB_AI_URL` is set (`rust-api/src/main.rs`), otherwise the main application pool; tenant context stays transaction-local on either connection. Keep `#[allow(dead_code)]` markers and tests on not-yet-wired scaffolding until an endpoint calls them.
- **Idempotency let-else:** after the `Replay` early return, the `IdempotencyResult::New` else-arm returns 500, never `unreachable!()` — `domain::error_response(StatusCode::INTERNAL_SERVER_ERROR, "idempotency outcome unavailable")` in `-> Response` handlers, plus `.into_response()` in `impl IntoResponse` handlers, and `return Err(StatusCode::INTERNAL_SERVER_ERROR)` only in `Result<_, StatusCode>` helpers. The else is unreachable by construction (the claim transaction rolls back on return), but a panic would still abort the request.
- **Route registration is once-only:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

All commands run from the repo root. The Dev Container stacks app-1/app-2/nginx behind PostgreSQL 17; `.devcontainer/.env` is gitignored and created by `scripts/dev-env-setup.sh --generate-env-only`.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. DB-backed `cargo test` fails closed when required DB env is missing: `RUST_DATABASE_URL` for readiness/handler tests, `ARIMA_DB_ADMIN_URL` for direct-DB fixtures, `ARIMA_OUTBOX_DATABASE_URL` for outbox tests. Pytest DB tests skip without DB env; `ARIMA_REQUIRE_DB_TESTS=1` / `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures. Qualification: `scripts/qualification/run-rust-qualification.sh` (needs `RUST_DATABASE_URL`, `cargo`, `psql`, `pg_isready`).

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, regenerate with `--generate-env-only`); do not remove the `arima-postgres-data` volume (destroys local DB state).

## Testing & quality

- `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`
- `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features` (DB-backed; see prerequisites above)
- `.venv/bin/ruff check app migrations tests` and `.venv/bin/pytest` (`testpaths = ["tests"]`, `pythonpath = ["."]`, ruff line-length 100)
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`.

`cargo test` / `cargo clippy` require `--locked`. The crate is bin-only: not-yet-wired public scaffolding needs `#[allow(dead_code)]` plus tests. Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`). Build the separate outbox-worker binary with `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker`.

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` defines `/arima-check`, `/arima-qualify`, `/arima-review` and loads `docs/agents/CODING-STANDARDS.md` as instructions. Permissions: `git push *` = ask (agent cannot push without user), `cargo publish *` = deny. `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask.

## CI

GitHub-hosted `ubuntu-24.04` with digest-pinned Postgres:17 + Redis:7.4 service containers. Main workflow: `.github/workflows/arima-core-qualification.yml`; full inventory: `docs/software/operations/github-actions.md`; delivery procedure: `docs/software/operations/delivery-pipeline.md`. Its PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI. Staging deploy target is Kubernetes (ADR-011, ADR-014); `.ship/` owns gate state — never hand-edit gate fields.

## Git discipline

- Multiple sessions may share this repo via worktrees: run `git worktree list` and `git status` before committing, and do your work in your own worktree (`git worktree add`) — do not switch the shared checkout's branch or commit into a tree dirtied by another session.
- The commit hook runs a gitleaks scan of the staged diff (`.pre-commit-config.yaml`); never bypass it with `--no-verify` — the CI secret-scan job is the enforced backstop.
- `git push *` and `gh pr merge *` prompt for approval (`opencode.json` permissions); approval is per action, not blanket.
- Merge only an exact head with green required CI: first update the PR branch with the latest target branch, resolve conflicts, re-verify, and push — green checks on a superseded head do not qualify the merge.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions for agents working in this repo. `README.md` is orientation; `docs/development/ENGINEERING-PLAYBOOK.md` owns lifecycle/review; `docs/development/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json` instructions. `docs/user/` is end-user guidance, not engineering policy.

## Architecture that changes how you work

- **Rust is canonical:** `rust-api/` (`arima-api`, edition 2024, Axum/Tokio/SQLx); toolchain pinned in `rust-toolchain.toml` (1.100.1, `rustfmt` + `clippy`). `main.rs` is the composition root. The crate is bin-only (no lib target), so `clippy -D warnings` fails on unused `pub` items — not-yet-wired scaffolding needs targeted `#[allow(dead_code)]` plus tests.
- **Outbox worker is a separate binary:** `rust-api/src/bin/outbox-worker.rs`, built by root `Dockerfile.outbox-worker`, with its own health server on `ARIMA_OUTBOX_HEALTH_PORT` (default 10001, `/health/live` + `/health/ready` only).
- **`web/` is vanilla HTML/CSS/JS** embedded with `include_str!` and served at `/app/`. **Rebuild Rust after any `web/` edit**; a unit test asserts asset linkage.
- **`app/` is the Python/FastAPI parity runtime**; root `Dockerfile` builds it, `rust-api/Dockerfile` builds the Rust API image. Cutover is roadmap-gated, not source-gated.
- **`integrations/php-client/`** is an independent PHP 8.5 Composer package, path-filtered `php-integration.yml`; no lockfile committed, so CI runs `composer update` then `composer install` in that directory.
- **PostgreSQL is authoritative.** `migrations/` (Alembic) is the single app-schema lineage; head is `0036_ai_least_privilege`. Never rename, reorder, or edit applied revisions. `supabase/migrations/` is a separate auth/RLS lineage — do not mix them. Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `ALTER TABLE ... DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` / `DROP COLUMN ... ON table`.
- **Modular monolith only:** no new service, broker, frontend build tree, or second migration system without an accepted ADR.
- **SQLx 0.9 is Postgres-only** (`default-features=false`, no `query!`). `sqlx::query` needs `SqlSafeStr`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- **jsonwebtoken 12** has exactly one crypto backend (`rust_crypto`); key constructors return `Result` — propagate, do not `unwrap` on production paths.
- **`api/openapi.yaml` is the contract.** The coverage script textually matches Rust `.route(...)` method+path only; it never starts the server and does not validate schemas. `/api/v1/accounts` remains documented without a Rust route.
- **Business routes omit `/api/v1`** in `.route(...)`; `main.rs` nests them under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are top-level.
- **`scripts/db/verify-runtime-security.sql`** is the runtime ACL contract, run by local bootstrap and `tests/test_tenant_rls.py`. It asserts direct and SET-reachable privileges for the runtime and outbox-worker roles. Keep it passing when you change grants, roles, or SECURITY DEFINER functions. Companion: `scripts/db/grant-runtime-privileges.sql`.

## Commands (repo root; use `--locked` for Cargo)

Do not run these locally when Docker/PostgreSQL is unavailable — use GitHub Actions instead.

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
cargo test --manifest-path rust-api/Cargo.toml --locked <name-substring>
.venv/bin/pytest tests/test_health.py::test_liveness_endpoint   # pytest node ID; testpaths = tests/
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh             # needs RUST_DATABASE_URL as arima_runtime
bash scripts/qualification/test-outbox-worker.sh                 # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head
.venv/bin/ruff check app migrations tests
.venv/bin/pytest
```

OpenCode shortcuts: `/arima-check`, `/arima-qualify`, `/arima-review` (defined in `opencode.json`; `arima-review` uses the `arima-reviewer` subagent, read-only).

## Local stack and routing

- Requires Docker Engine + Compose v2; the only Compose file is `.devcontainer/compose.yaml`, and bootstrap creates ignored `.devcontainer/.env` (mode 0600). Use `bash scripts/arima-rust.sh up` / `down`.
- `arima-rust.sh build|check|run` run via `compose exec app-1` — bring the stack up first; `setup|start|up` bring it up themselves.
- Two Rust API instances behind Nginx: direct `127.0.0.1:8000`, Nginx `127.0.0.1:8080`. Keep the `arima-postgres-data` volume; do not delete it to reset.
- Direct `cargo run` binds `PORT` (default 10000). Outbox worker is opt-in `outbox` Compose profile: needs `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS except loopback; no creds/query/fragment), `ARIMA_OUTBOX_WEBHOOK_SECRET` (>=32 chars).
- `/metrics` is unauthenticated/internal-only (build identity, DB readiness/pool, HTTP series); local Nginx proxies it on loopback — any public ingress must explicitly exclude `/metrics`.

## Environment and tests

- Env contracts: `docs/operations/environment-variables.md`, `docs/operations/outbox-worker.md`; source reads are authoritative where docs lag. The API starts without OIDC (protected requests fail closed), but exits at startup unless `RUST_DATABASE_URL` or `DATABASE_URL` is set.
- Rust DB-backed tests panic on missing env (`VarError::NotPresent`): unit tests need `ARIMA_DB_ADMIN_URL`; readiness/handler tests need `RUST_DATABASE_URL`. Outbox integration test skips when either `ARIMA_DB_ADMIN_URL` or `ARIMA_OUTBOX_DATABASE_URL` is unset — a green run without them does not cover the outbox; `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures.
- Python `pytest` skips DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` are unset; `ARIMA_REQUIRE_DB_TESTS=1` turns skips into failures and requires both variables at configure.
- `GET /health/ready` is `SELECT 1`; `/health/live` and `/health/startup` have no DB.

## CI and git discipline

- All CI/CD runs on GitHub-hosted runners (`ubuntu-24.04`); no local Docker or test execution qualifies. Remote qualification: `gh workflow run arima-core-qualification.yml --ref <branch>`, then `gh run watch <run-id>`. Remote PHP: `gh workflow run php-integration.yml --ref <branch>`.
- `arima.code-workspace` tasks wrap the same commands; none verify local HEAD matches origin, so push first or you qualify a stale head (check drift: `git rev-list --count origin/main..<branch>`).
- `opencode.json` permissions: `git push *`, `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` all require **ask**; `cargo publish *` is **deny**. Ask before committing, force pushes, merges, or deployments.
- Git identity is already set (`nyeinpyaesone-ui` / `nyeinpyaesone-ui@users.noreply.github.com`); do not change it. Stage explicit paths and check `git diff --cached --stat`.
- `.pre-commit-config.yaml` is present (gitleaks v8.30.1, client-side secret scan); no `.git/hooks/pre-commit` is installed, so commits proceed without a local hook unless `pre-commit install` is run.
- Work in a clean worktree/branch off `origin/main`. PR refs for closed/merged PRs: `gh pr list --state all`. GitHub API calls can TLS-timeout — retry; git refs are the source of truth.
- Pushing `refs/tags/v0.1.0` fails server-side (GH013, phantom rules-engine state; GitHub Support ticket pending). Do not re-run probe experiments. All other tag names push fine.

## Non-negotiable constraints

- Financial/inventory writes are tenant-scoped, permission-checked, idempotent, audited in one transaction; posted journals, stock movements, audit records immutable.
- Tenant context is transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent with pooled connections.
- Outbox delivery is at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`. Worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; max in-flight defaults to 8 (1–32), lease defaults to 60s (min 30s) and must exceed the 10s HTTP timeout.
- Money and quantities use exact `NUMERIC` end-to-end — never float for ledger/stock.
- SHA-256 hex digests are zero-padded 64-char lowercase (`{:02x}` per byte); encoding changes silently break replay and signed claims.

## Known traps (look present but are not)

- Error envelope `trace_id` is the normalized `x-request-id`; structured JSON logging default (`ARIMA_LOG_FORMAT=text` for text); no W3C `traceparent` or OpenTelemetry export.
- `/metrics` excludes outbox metrics (worker logs them); API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`); no MCP endpoint wired; `rust-api/src/ai_tools.rs` MCP scaffolding under `#[allow(dead_code)]` — keep markers and tests until an endpoint calls them.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (migration `0027_idempotency_retention`, no scheduler); runtime role has no `DELETE` on `idempotency_keys`; dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh`.

## Ponytail skill

Allowed at `lite` or `full` only, never `ultra`. It never overrides arima standards: tenant-scoped permission-checked idempotent audited financial writes, transaction-local `set_config('app.tenant_id', ...)`, `NUMERIC` for money/quantities, SQLx parameterized/`SqlSafeStr` safety, outbox idempotency keys, `#[allow(dead_code)]` only on tested not-yet-wired scaffolding. Follow Ponytail-assisted changes with `/arima-review`.

## Key references

- `docs/development/CODING-STANDARDS.md` — coding standards (loaded via `opencode.json`)
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/DEVELOPER-GUIDE.md` — developer guide
- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — boundaries and accepted ADRs
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/operations/outbox-worker.md` — worker contract, metrics grant list, replay runbook
- `docs/integration/API-CONTRACT.md` — Python/Rust parity contract

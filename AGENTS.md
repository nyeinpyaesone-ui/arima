# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions for agents working in this repo. `README.md` is orientation; `docs/development/ENGINEERING-PLAYBOOK.md` owns lifecycle/review; `docs/development/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json` instructions. `docs/user/` is end-user guidance, not engineering policy.

## Architecture that changes how you work

- **Rust is canonical:** `rust-api/` (`arima-api`, edition 2024, Axum/Tokio/SQLx); toolchain pinned in `rust-toolchain.toml` (1.100.1, `rustfmt` + `clippy`). `main.rs` is the composition root. The crate is bin-only (no lib target), so `clippy -D warnings` fails on unused `pub` items — not-yet-wired scaffolding needs targeted `#[allow(dead_code)]` plus tests.
- **Outbox worker is a separate binary:** `rust-api/src/bin/outbox-worker.rs`, built by root `Dockerfile.outbox-worker`, with its own health server on `ARIMA_OUTBOX_HEALTH_PORT` (default 10001, `/health/live` + `/health/ready` only).
- **`web/` is vanilla HTML/CSS/JS** embedded with `include_str!` and served at `/app/`. **Rebuild Rust after any `web/` edit**; a unit test asserts asset linkage.
- **`app/` is the Python/FastAPI parity runtime**; root `Dockerfile` builds it, `rust-api/Dockerfile` builds the Rust API image. Cutover is roadmap-gated, not source-gated.
- **`integrations/php-client/`** is an independent PHP 8.5 Composer package, path-filtered `php-integration.yml`; no lockfile committed, so CI runs `composer update` then `composer install` in that directory.
- **PostgreSQL is authoritative.** `migrations/` (Alembic) is the single app-schema lineage; head is `0036_ai_least_privilege`. Never rename, reorder, or edit applied revisions. `supabase/migrations/` is a separate auth/RLS lineage — do not mix them. Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `ALTER TABLE ... DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` / `DROP COLUMN ... ON table`.
- **Supabase boundary:** `supabase/config.toml` is project `arima` on Postgres 17 with the custom access-token hook disabled locally; `supabase/migrations/` + `supabase/tests/` are a separate hosted-auth/RLS lineage for disposable fixtures, never Alembic history. No Supabase Storage server/buckets are wired in this repo — do not assume object storage exists or move ERP state/files there without an ADR. The Rust API does not use the Supabase Data API or a service-role key.
- **Hosted Postgres TLS:** `supabase/prod-ca-2021.crt` is a public CA (SHA-256 `80:70:25:AD:…:CA:FA`, expires 2031-04-26) baked into Rust/outbox images at `/etc/ssl/arima/prod-ca-2021.crt`. Hosted DB secret URLs must carry `sslmode=verify-full&sslrootcert=<path>`; cert presence alone does not enable verification. Never downgrade to `require`/`prefer`, and keep local loopback Compose URLs TLS-free.
- **Modular monolith only:** no new service, broker, frontend build tree, or second migration system without an accepted ADR.
- **Staging is the only k8s path:** `k8s/staging/` + `kubernetes-staging-manifest-validation.yml` deploy via manual dispatch (`image-tag=<published tag>`) or `workflow_call` (immutable api/worker digests). There is no production k8s deploy in this repo; do not invent one.
- **SQLx 0.9 is Postgres-only** (`default-features=false`, no `query!`). `sqlx::query` needs `SqlSafeStr`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- **jsonwebtoken 12** has exactly one crypto backend (`rust_crypto`); key constructors return `Result` — propagate, do not `unwrap` on production paths.
- **`api/openapi.yaml` is the contract.** The coverage script textually matches Rust `.route(...)` method+path only; it never starts the server and does not validate schemas. `/api/v1/accounts` remains documented without a Rust route.
- **Business routes omit `/api/v1`** in `.route(...)`; `main.rs` nests them under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`, `/api/v1/mcp`) are top-level.
- **`scripts/db/verify-runtime-security.sql`** is the runtime ACL contract, run by local bootstrap and `tests/test_tenant_rls.py`. It asserts direct and SET-reachable privileges for the runtime and outbox-worker roles. Keep it passing when you change grants, roles, or SECURITY DEFINER functions. Companion: `scripts/db/grant-runtime-privileges.sql`.

## Current Ship Pipeline State (2026-12-22)

- **Phase:** 7 (Provision) — blocked on 11 owner inputs
- **Last completed:** Phase 6 (Prod-prep) ✅ at commit `444a67c`
- **QA judge:** 80/70 PASS (phase 4)
- **Type:** `full` (10 phases: 0→1→2→3→4→5→6→7→8→9)

### Phase 7 Provision — Owner Inputs Required (All ⛔)

| Input | Description |
|-------|-------------|
| `KUBE_CONFIG_STAGING` | Staging cluster kubeconfig (secret) |
| `STAGING_KUBE_CONTEXT` | Kube context name (must not contain "prod") |
| Staging PostgreSQL | Separate `runtime`/`worker`/`migrator` roles (non-super, NOBYPASSRLS) |
| Staging OIDC | Issuer URL + client config |
| Webhook receiver | Approved HTTPS endpoint (no creds/query/fragment) |
| Secret delivery | Mechanism to deliver secrets to staging (never in chat/logs/repo) |
| Alert destination | Telegram / email / PagerDuty channel |
| Backup/restore destination | S3 / GCS / volume snapshot target |
| NetworkPolicy | Default-deny for `arima-staging` namespace |

**Pipeline cannot advance until these exist.** No code change unblocks provision.

## Open Issues — Prioritized Execution Order

| Priority | Issue | Title | Why | Effort |
|----------|-------|-------|-----|--------|
| **1** | **#53** | infra(ci): restore Actions job admission & enforce main release gates | CI is gate for all changes. Main ruleset `enforcement=disabled`, `main` unprotected. Rust Core fails on PG17 image pull (`toomanyrequests`). | M (admin) |
| **2** | **#112** | security(db): enforce AI boundary with least-privilege grants | AI path has blanket DML on finance tables. Needs Alembic migration + negative PG tests. Owner comments define boundary. | L |
| **3** | **#142** | docs(supabase): reconcile live tenant-hook ACL & migration history | Live ACL/docs drift. Read-only fix. Maps to P6-7 (stale pre-deployment-runbook). | S |
| **4** | **#115** | feat(outbox): automate bounded dead-letter replay | Runbook documents replay; operator SQL exists but no app-level bounded replay with dry-run/audit. | M |
| **5** | **#113** | chore(db): add bounded idempotency-key retention & pruning | Migration `0027` + tests exist; needs scheduling/policy/qualification. P6-5 (backup/retention). | S-M |
| **6** | **#111** | feat(observability): populate trace_id + structured logs | Required for production debugging. No request-id middleware exists. | M |
| **7** | **#54** | test: qualify inventory/procurement/fulfillment lifecycles | Disposable PG tests with `NOBYPASSRLS` runtime role. Branch `work/issue-54` 218 behind. | L |
| **8** | **#55** | test: qualify treasury/settlement invariants | Same pattern as #54. Policy decision needed on unmatched bank items. Branch `work/issue-55` 218 behind. | L |
| **9** | **#52** | perf(postgres): optimize finance aging report queries | Optimization only. Requires disposable PG + `EXPLAIN ANALYZE` before/after. Branch `work/issue-52` 218 behind. | M |

**Dependencies:** #53 → #112 → #142 → (#115, #113, #111 in parallel) → (#54, #55 in parallel) → #52

**Start with #53** — only a repository administrator can fix runner admission and ruleset enforcement.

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
(cd integrations/php-client && composer update && composer install && composer test)  # no lockfile committed
# DB role/RLS audit (admin URL only; hosted URLs need verify-full sslrootcert/PGSSLROOTCERT)
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/db/grant-runtime-privileges.sql
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/db/verify-runtime-security.sql
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/qualification/rls-audit.sql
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

## Supabase/Postgres operations

- Keep DB identities separate: admin for local bootstrap/fixtures/grants only; `arima_runtime` for API/Python; `arima_migrator` for Alembic only; `arima_outbox_worker` for granted `arima_outbox_*` functions only; optional `arima_ai` for the AI supplier read. Runtime/migrator/worker roles must stay non-superuser, non-owner, `NOBYPASSRLS`; verify attributes/grants, not just URL usernames.
- Before Postgres schema/query/RLS/index/pooling changes, load `supabase-postgres-best-practices`; keep predicates transaction-local and tenant-aware, and validate with the full migration lineage plus grants/`verify-runtime-security.sql`/`rls-audit.sql` on a disposable DB, not by probing hosted prod.
- `psql`/Alembic against hosted Postgres use libpq TLS (`sslmode=verify-full` + `sslrootcert`, or `PGSSLROOTCERT`); against local Compose they stay loopback/plain. Never print or paste connection URLs/passwords.
- Rust API pool is capped at 10 connections with a 5s acquire timeout; do not add session-persistent tenant context, long transactions across network calls, or direct table access for the outbox worker.

## CI and git discipline

- All CI/CD runs on GitHub-hosted runners (`ubuntu-24.04`); no local Docker or test execution qualifies. Remote qualification: `gh workflow run arima-core-qualification.yml --ref <branch>`, then `gh run watch <run-id>`. Remote PHP: `gh workflow run php-integration.yml --ref <branch>`. Judge exact-head runs only — push and pull-request events are separate, so a green push does not prove the PR head (or vice versa).
- Core qualification job names are load-bearing: `Rust compile and release build` + `Rust and PostgreSQL qualification`, plus `trusted-gate` (non-PR events only). The supabase trio (`supabase-rls-acl-qualification`, `supabase-tenant-hook-qualification` on every PR/push to `main`/`arima`; `supabase-cli-migration-qualification` path-filtered to `supabase/**`, `migrations/**`, `alembic.ini`) gates schema work separately — a green core run does not cover them.
- Publishing happens only from tag-driven `release.yml` (`refs/tags/v*` push, or `workflow_dispatch` targeting the tag ref) via `reusable-container-publish.yml`; `main` pushes never publish. Alongside qualification: `secret-scan.yml` (gitleaks), `hadolint.yml`, `rust-clippy.yml`, `dependency-security.yml`, `security-scans.yml`.
- **Branch filters updated (2026-12-22):** All 11 CI workflows now include `feat/supabase-db-tls-wiring` branch alongside `arima` and `main`.
- GitHub Environment branch policies are automated by `scripts/operations/configure-github-environments.sh` (dry-run by default; `--apply` only changes deployment branch policies, preserving existing wait-timer/reviewer settings and never reading/printing secret values; `--require-names` fails on missing expected secret/variable names).
- `arima.code-workspace` tasks do not verify local HEAD matches origin, so push first or you qualify a stale head (check drift: `git rev-list --count origin/main..<branch>`). Dev Container checks are only fmt-check + Clippy + `cargo test` with devcontainer DB env (no image builds, OpenAPI coverage, or outbox script); host `Run checks` uses `arima-rust.sh check` via `compose exec app-1` and needs the stack already up. Remote trigger/watch tasks use the current branch only.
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
- AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`) exposed through AI agent runs and the read-only MCP endpoint (`POST /api/v1/mcp`); tenant/actor always come from the verified caller token and `ai_tools::execute_read_tool` remains the single audited execution path. No mutating MCP tools.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (migration `0027_idempotency_retention`, no scheduler); runtime role has no `DELETE` on `idempotency_keys`; dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh`.

## Ponytail skill

Allowed at `lite` or `full` only, never `ultra`. It never overrides arima standards: tenant-scoped permission-checked idempotent audited financial writes, transaction-local `set_config('app.tenant_id', ...)`, `NUMERIC` for money/quantities, SQLx parameterized/`SqlSafeStr` safety, outbox idempotency keys, `#[allow(dead_code)]` only on tested not-yet-wired scaffolding. Follow Ponytail-assisted changes with `/arima-review`.

## Key references

- `docs/development/CODING-STANDARDS.md` — coding standards (loaded via `opencode.json`)
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/DEVELOPER-GUIDE.md` — developer guide
- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — boundaries and accepted ADRs
- `docs/operations/environment-variables.md` — env/secret contract including hosted Postgres TLS
- `docs/operations/outbox-worker.md` — worker contract, metrics grant list, replay runbook
- `docs/architecture/rls-audit.md` / `docs/operations/pre-deployment-runbook.md` — DB role/RLS audit and grant-after-schema-change psql commands
- `docs/integration/API-CONTRACT.md` — Python/Rust parity contract
- `.ship/state.yml` — pipeline state (current_phase=7, last_completed=6)
- `.ship/handoffs/6-prod_prep.yml` — phase 6 decisions and open findings P6-1..P6-8
# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions. `README.md` is orientation only; `docs/development/ENGINEERING-PLAYBOOK.md` owns lifecycle/review, and `docs/development/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json`. `docs/user/` is end-user guidance, not engineering policy.

## Architecture that changes how you work

- Rust is canonical: `rust-api/` (`arima-api`, edition 2024, Axum/Tokio/SQLx); toolchain pinned in `rust-toolchain.toml` (1.100.1 + rustfmt/clippy). `main.rs` is the composition root; the outbox worker is `rust-api/src/bin/outbox-worker.rs`, built by root `Dockerfile.outbox-worker` and exposing its own health server on `ARIMA_OUTBOX_HEALTH_PORT` (default 10001, same `/health/live` + `/health/ready`). The crate is bin-only (no lib target), so clippy `-D warnings` fails on unused `pub` items; not-yet-wired scaffolding needs targeted `#[allow(dead_code)]` plus tests.
- `web/` is vanilla HTML/CSS/JS embedded with `include_str!` and served at `/app/`. **Rebuild Rust after any `web/` edit**; a unit test asserts asset linkage. Browser sign-in (Authorization Code + PKCE in a popup) reads only the public `{issuer, client_id}` from same-origin `GET /app/config.json` (`ARIMA_OIDC_CLIENT_ID`; issuer derived as for token validation); when either is null the paste-token flow is the fallback. Access token, PKCE verifier and state stay in page memory only. The popup exchanges the code directly with the provider's discovered token endpoint, so the provider must allow browser CORS and the exact `{origin}/app/` redirect URI.
- `app/` is the Python/FastAPI parity runtime; root `Dockerfile` still builds it, while `rust-api/Dockerfile` builds the Rust API image. Cutover is gated by the roadmap, not source presence.
- `integrations/php-client/` is an independent PHP 8.5 Composer package, tested by path-filtered `php-integration.yml`; no lockfile is committed, so CI runs `composer update` then `composer install` inside that directory.
- PostgreSQL is authoritative. `migrations/` (Alembic) is the single app-schema lineage (head `0035_ap_payment_controls`); never rename, reorder, or edit applied revisions. `supabase/migrations/` is a separate auth/RLS tooling lineage — do not mix them. Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `ALTER TABLE ... DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` and `DROP COLUMN ... ON table`.
- Modular monolith only: no new service, broker, frontend build tree, or second migration system without an accepted ADR. ADR-009/010 are accepted; ADR-011 accepts `k8s/staging/` and the gated staging workflow for staging only — production cutover remains explicitly out of scope.
- SQLx 0.9 is Postgres-only (`default-features=false`, no `query!`). `sqlx::query` needs `SqlSafeStr`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- jsonwebtoken 12 has exactly one crypto backend (`rust_crypto`); key constructors return `Result` — propagate, do not unwrap on production paths.
- `api/openapi.yaml` is the contract. The coverage script textually matches Rust `.route(...)` method+path only; it never starts the server and does not validate request/response schemas. `/api/v1/accounts` remains documented without a Rust route.
- `scripts/db/verify-runtime-security.sql` is the runtime ACL contract, executed by local bootstrap and by `tests/test_tenant_rls.py`. It asserts direct **and SET-reachable** privileges for both the runtime and outbox-worker roles (registry columns, protected functions, ownership); keep it passing whenever you change grants, roles or SECURITY DEFINER functions. Its companion `scripts/db/grant-runtime-privileges.sql` is the grant/revoke source run after migrations.

## Commands (repo root; use `--locked` for Cargo)

Do not run these locally when the Docker daemon or PostgreSQL is not available in the current environment; use GitHub Actions on GitHub-hosted runners to verify instead.

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

cargo test --manifest-path rust-api/Cargo.toml --locked <name-substring>
.venv/bin/pytest tests/test_health.py::test_liveness_endpoint   # pytest node ID; testpaths = tests/

bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh           # needs RUST_DATABASE_URL as arima_runtime (NOBYPASSRLS), psql, pg_isready
bash scripts/qualification/test-outbox-worker.sh               # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head

.venv/bin/ruff check app migrations tests
.venv/bin/pytest
```

- OpenCode shortcuts: `/arima-check`, `/arima-qualify`, `/arima-review`.
- Ponytail skill (`~/.config/opencode/skills/ponytail`, global) is allowed at `lite` or `full` level only, never `ultra`. It never overrides arima standards: tenant-scoped permission-checked idempotent audited financial writes in one transaction, transaction-local `set_config('app.tenant_id', ...)`, `NUMERIC` for money and quantities, SQLx parameterized/`SqlSafeStr` safety, outbox idempotency keys, and `#[allow(dead_code)]` only on tested not-yet-wired scaffolding. Follow Ponytail-assisted changes with `/arima-review`.
- `arima-rust.sh build|check|run` only `compose exec app-1` — bring the stack up first; `setup|start|up` bring it up themselves. CI's Compose smoke uses `dev-env-setup.sh --in-container --skip-rust-checks` to avoid duplicating dedicated Rust steps.
- CI caches the pinned Rust toolchain (`~/.rustup`), Cargo registry/git data, `rust-api/target`, and downloaded pinned tool archives (Trivy, actionlint, Supabase CLI) via pinned `actions/cache`; pip, security-tool binary, and Buildx GHA caches are configured. Restored tool archives are checksum-verified again; never cache the Trivy vulnerability DB (`~/.cache/trivy`). Do not add a second cargo cache. Repository Actions policy only permits GitHub-owned or verified allowed actions, so do not introduce third-party cache actions.

## Local stack and routing

- Requires Docker Engine + Compose v2; the only Compose file is `.devcontainer/compose.yaml`, and bootstrap creates ignored `.devcontainer/.env`. Use `bash scripts/arima-rust.sh up` / `down`.
- Two Rust API instances sit behind Nginx (least-conn, passive failover): direct `127.0.0.1:8000`, Nginx `127.0.0.1:8080`. Keep the `arima-postgres-data` volume; do not delete it to reset.
- Direct `cargo run` binds `PORT` (default 10000). Outbox worker is an opt-in `outbox` Compose profile: needs `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS except loopback; no creds/query/fragment), `ARIMA_OUTBOX_WEBHOOK_SECRET` (>=32 chars).
- Business routes omit `/api/v1` in `.route(...)`; `main.rs` nests them under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are top-level. Preview registers `/app/`, but the spec path is `/app`.

## Execute (`arima.code-workspace` tasks)

Run these from the repo root. The workspace tasks in `arima.code-workspace` are thin wrappers around the same commands; none verify that local HEAD matches `origin/<branch>`, so push first or you qualify a stale remote head (check drift with `git rev-list --count origin/main..<branch>`).

- **Start/stop dev stack:** `bash scripts/arima-rust.sh up` / `down` — mechanics, ports and volume rules are in "Local stack and routing" above.
- **Run checks:** `bash scripts/arima-rust.sh check` (fmt → clippy `-D warnings` → PG-backed tests inside `app-1`; needs the stack up and `RUST_DATABASE_URL`). OpenCode shortcut: `/arima-check`.
- **Remote qualification:** `gh workflow run arima-core-qualification.yml --ref <branch>`, then `gh run watch <run-id>`. Dispatches `arima-core-qualification.yml` (jobs `Rust compile and release build` + `Rust and PostgreSQL qualification`) on GitHub-hosted runners; no local Docker or test execution.
- **Remote PHP qualification:** `gh workflow run php-integration.yml --ref <branch>`. Path-filtered; runs `composer update` then `composer install` inside `integrations/php-client/` (no committed lockfile), then PHPUnit on the runner.

## Environment and tests

- Environment-variable contracts live in `docs/operations/environment-variables.md` and `docs/operations/outbox-worker.md`; source reads are authoritative where docs lag. The API starts without OIDC (protected requests fail closed), but the binary exits at startup unless `RUST_DATABASE_URL` or `DATABASE_URL` is set, even though `AppState.database` is optional.
- Supabase tenant hook (disabled locally): trusted admin provisions `public.arima_tenant_memberships` and `auth.users.raw_app_meta_data.active_tenant_id`; never use `user_metadata`. Only `status='active'` memberships count; missing/malformed/suspended/revoked membership fails token issuance closed. Hook emits only `tenant_id` (UUID); permissions come from the API DB after issuer/subject/tenant verification.
- Rust DB-backed tests panic on a missing env var (`VarError::NotPresent`): unit tests need `ARIMA_DB_ADMIN_URL`; readiness/handler tests need `RUST_DATABASE_URL`. The outbox integration test instead skips with a print when either `ARIMA_DB_ADMIN_URL` or `ARIMA_OUTBOX_DATABASE_URL` is unset — a green `cargo test` without them does not cover the outbox; `ARIMA_REQUIRE_OUTBOX_TEST=1` turns that skip into a failure.
- Python `pytest` skips DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` are unset (`tests/conftest.py`); a bare green run proves only unit tests, and `ARIMA_REQUIRE_DB_TESTS=1` turns the skips into failures and requires both variables at pytest configure.
- API `GET /health/ready` is `SELECT 1`; `/health/live` and `/health/startup` have no DB; `/metrics` exposes build identity (`version`/`ARIMA_BUILD_REVISION`), DB readiness/pool and HTTP series, and is unauthenticated/internal-only: local Nginx proxies it on loopback, so any public ingress must explicitly exclude `/metrics`. The outbox worker serves `/health/live` + `/health/ready` only. Passing a health/auth slice is not backend parity; parity means Python suite + CI PG-backed readiness + Compose smoke.

## CI and git discipline

- Core qualification triggers on PRs/pushes to `main` and `arima`, merge groups, manual dispatch, and `workflow_call`. Keep job names `Rust compile and release build` and `Rust and PostgreSQL qualification` stable.
- Three more qualification workflows gate schema work: `supabase-rls-acl-qualification.yml` and `supabase-tenant-hook-qualification.yml` run on every PR/push to `main`/`arima`; `supabase-cli-migration-qualification.yml` runs on pushes touching `supabase/**`, `migrations/**` or `alembic.ini` and applies the full Alembic lineage apply → downgrade → re-apply via Supabase CLI. It is the check that catches downgrade SQL bugs: it failed PR #138 at merge commit `0be85bc` on `0035`'s `DROP POLICY`-after-`DROP TABLE` while the other qualification jobs were green or cancelled.
- Judge only exact-head results: push and pull-request runs are separate events; queued, skipped, startup-failed, stale-head or incomplete runs are not passes.
- All CI/CD jobs run on GitHub-hosted runners (`ubuntu-24.04`); do not add persistent runner hosts, custom runner labels, runner registration scripts, or host-local cache dependencies. PR and merge-group checks never publish. Trusted non-PR events must pass the required hosted `Rust compile and release build` and `Rust and PostgreSQL qualification` jobs plus `trusted-gate`; manual dispatch reaches the trusted gate only from `main`/`arima` or a release `refs/tags/v*` run.
- Publishing happens only from tag-driven `release.yml` via `reusable-container-publish.yml`: `main` pushes do not publish or auto-deploy. Staging deploy is manual dispatch on `main` (`deploy=true`, `confirm=arima-staging`, `image-tag=<published tag>`) or a `workflow_call` caller on `main` (`auto-deploy=true`, `confirm=arima-staging`, `api-digest`/`worker-digest`, explicit `KUBE_CONFIG_STAGING`), through `kubernetes-staging-manifest-validation.yml` (`environment: staging`, pre-apply digest scan, captured-revision rollback).
- Release calls core qualification via `workflow_call` with `version`/`release-artifacts`; `release.yml` `workflow_dispatch` must target the release tag ref. GHCR publishing is centralized in `reusable-container-publish.yml`; release's `qualification` and `docker-publish` call sites both grant `packages: write`. PR validation builds all three images and checks non-root invariants without pushing.
- Workflow hygiene: explicit least-privilege `permissions` (top-level `contents: read`), actions pinned to commit SHAs, images digest-pinned (`tag@sha256:...`), no `pull_request_target`, only `secrets.GITHUB_TOKEN` except the staging deploy job's `KUBE_CONFIG_STAGING` secret (the `STAGING_KUBE_CONTEXT` is a variable, not a secret), and no `${{ }}` inside `run:` — hoist into `env:`.
- Local linting is partial: `bash -n` works, but `shellcheck`, `actionlint` and `yamllint` are not installed by default (CI installs actionlint); `PyYAML` is pinned in `requirements.txt`. This box is aarch64 — fetch `*_linux_arm64` release assets.
- Ask the user before committing (repo-local git identity may or may not be set; prefer a GitHub `…@users.noreply.github.com` address). The installed `.git/hooks/pre-commit` is orphaned — there is no `.pre-commit-config.yaml` in the repo — so every commit fails unless `PRE_COMMIT_ALLOW_NO_CONFIG=1` is set. Work in a clean worktree/branch off `origin/main`; stage explicit paths and check `git diff --cached --stat`.
- PR refs exist for closed/merged PRs: use `gh pr list --state all` for state. GitHub API calls can TLS-timeout here — retry; git refs are the source of truth. Use an isolated worktree for PR heads and check `git rev-list --count origin/main..pr-<N>` for drift.
- Status 2026-12-22: pushing the exact ref `refs/tags/v0.1.0` fails server-side (GH013 "creations being restricted") while every other tag name pushes fine. Exhaustively tested and proven: all creation paths (receive-pack lightweight+annotated, REST, GraphQL, Releases materialization), all actors (user PAT and `GITHUB_TOKEN`), invisible to every rules API, un-bypassable by an active ruleset with working admin bypass. It is phantom rules-engine state on GitHub's side — **do not re-run probe experiments**; the annotated tag is staged locally at `e7b137d`, and one `git push origin v0.1.0` fires `release.yml` once GitHub Support lifts the block.

## Non-negotiable constraints

- Financial/inventory writes are tenant-scoped, permission-checked, idempotent, and audited in the same transaction; posted journals, stock movements, and audit records are immutable.
- Tenant context is transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent with pooled connections.
- Outbox delivery is at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`. The worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; max in-flight defaults to 8 (1–32), lease defaults to 60s (min 30s) and must exceed the 10s HTTP timeout.
- Money and quantities use exact `NUMERIC` end-to-end — never float for ledger/stock.
- SHA-256 hex digests are zero-padded 64-char lowercase (`{:02x}` per byte); encoding changes silently break replay and signed claims.

## Known traps (look present but are not)

- The error envelope's `trace_id` is the normalized/generated `x-request-id`, and structured JSON logging is the default (`ARIMA_LOG_FORMAT=text` for text); there is no W3C `traceparent` propagation or OpenTelemetry export.
- API `/metrics` covers build identity, DB readiness/pool and HTTP series, but not outbox metrics: the worker logs aggregate outbox metrics, while the API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- The AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`) and `ai_agent_runs` audit exist; the AI agent-run endpoints are wired, but no MCP endpoint is wired, the runtime DB grant has blanket DML with no `journal_entries` carve-out, and `ai_agent_runs` retains runtime `DELETE` ACL guarded only by its trigger.
- `rust-api/src/ai_tools.rs` carries not-yet-wired MCP scaffolding under `#[allow(dead_code)]`: `can_use_tool`/`tool_descriptors` and `ToolAuditContext::mcp_tool_call` (entity `mcp_tool_call`, actions `mcp.tool.executed`/`mcp.tool.denied`); live AI-agent-run rows (`/api/v1/ai/agent/runs`, `/api/v1/ai/agent/runs/{run_id}`) stay `ai_agent_run` with `ai.agent.tool.executed`/`ai.agent.tool.denied`. Keep those allow markers and constructor/descriptor tests until an endpoint calls them.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (migration `0027_idempotency_retention`, no scheduler), and the runtime role has no `DELETE` on `idempotency_keys`; dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh` and `integrations.outbox.reconcile` is unused.
- Dependency advisory scanning lives in `dependency-security.yml` (cargo-deny advisories, PR dependency-review, weekly) and `security-scans.yml` (cargo-audit plus a HIGH/CRITICAL Trivy image scan on lockfile/Dockerfile changes), and pinned Trivy container-image scans (fixable CRITICAL advisories) run in core qualification, before the reusable publisher pushes tags, and again on exact digests in staging deploy; release publication pushes immutable version tags only (no `:latest`).

## Key references

- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — boundaries and accepted ADRs
- `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` — current status; historical PR checkpoints and `MASTER-`/`REMAINING-` snapshots are stale
- `docs/architecture/repository-structure.md` — module boundaries
- `docs/integration/API-CONTRACT.md` — Python/Rust parity contract
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/operations/pre-deployment-runbook.md` — merge order, hosted schema rollout, release and staging gates
- `docs/operations/idempotency-retention.md` — operator pruning window/runbook
- `docs/operations/outbox-worker.md` — worker contract, metrics grant list, replay runbook
- `docs/operations/KUBERNETES-STAGING-PLAN.md` — staging prerequisites/preflight
- `docs/operations/api-agent-integration.md` — agent/MCP integration boundary and deployment policy (some status/env text lags source)
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/CODING-STANDARDS.md` — coding standards
- `docs/development/DEVELOPER-GUIDE.md` — developer guide

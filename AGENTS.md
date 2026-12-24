# AGENTS.md — ARIMA Operations Platform

Compact engineering instructions for agents working in this repo. `README.md` is orientation; `docs/development/ENGINEERING-PLAYBOOK.md` owns lifecycle/review; `docs/development/CODING-STANDARDS.md` is loaded into OpenCode via `opencode.json` instructions. `docs/user/` is end-user guidance, not engineering policy.

Keep this file stable: volatile facts (migration head, toolchain/dependency versions) are referenced or derived, never duplicated here, so routine changes don't churn the instructions.

## Architecture that changes how you work

- **Rust is canonical:** `rust-api/` (`arima-api`, edition 2024, Axum/Tokio/SQLx); toolchain pinned in `rust-toolchain.toml` (components: `rustfmt` + `clippy`; version lives only there). `main.rs` is the composition root. The crate is bin-only (no lib target), so `clippy -D warnings` fails on unused `pub` items — not-yet-wired scaffolding needs targeted `#[allow(dead_code)]` plus tests.
- **Outbox worker is a separate binary:** `rust-api/src/bin/outbox-worker.rs`, built by root `Dockerfile.outbox-worker`, with its own health server on `ARIMA_OUTBOX_HEALTH_PORT` (default 10001, `/health/live` + `/health/ready` only).
- **`web/` is vanilla HTML/CSS/JS** embedded with `include_str!` and served at `/app/`.
- **`app/` is the Python/FastAPI parity runtime**; root `Dockerfile` builds it, `rust-api/Dockerfile` builds the Rust API image. Cutover is roadmap-gated, not source-gated.
- **`integrations/php-client/`** is an independent PHP Composer package (version per its own `composer.json`), path-filtered `php-integration.yml`; no lockfile committed, so CI runs `composer update` then `composer install` in that directory.
- **PostgreSQL is authoritative.** `migrations/` (Alembic) is the single app-schema lineage; head is the newest revision in `migrations/versions/` (`ls migrations/versions/ | sort | tail -1`). Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `ALTER TABLE ... DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` / `DROP COLUMN ... ON table`.
- **Database roles** (created by `scripts/db/bootstrap-roles.sql`, all NOSUPERUSER/NOCREATEDB/NOCREATEROLE/NOINHERIT/NOBYPASSRLS): `arima_admin` (bootstrap only), `arima_runtime` (API — DML on tenant tables via RLS), `arima_migrator` (owns schema objects, applies Alembic), `arima_outbox_worker` (EXECUTE-only on outbox SECURITY DEFINER functions), `arima_ai` (read-only `SELECT(id, code, name, is_active)` on `suppliers` via migration `0036`).
- **Modular monolith only:** no new service, broker, frontend build tree, or second migration system without an accepted ADR.
- **Kubernetes staging is the accepted deploy platform** (ADR-011, ADR-014; plan `docs/operations/KUBERNETES-STAGING-PLAN.md` authorizes staging qualification only, never prod changes). `k8s/staging/` holds digest-pinned kustomize manifests (namespace `arima-staging`); `kubernetes-staging-manifest-validation.yml` is path-filtered (manifests, outbox-worker sources, preflight script/tests, deploy scan scripts, plan/ADRs/deployment runbooks) and renders + kubeconform-validates + runs `scripts/operations/staging-deploy-preflight.py`. The checked-in template intentionally fails preflight (zero-digest placeholders); the default-deny NetworkPolicy manifest is checked in and required, while approved narrow exceptions and live validation remain operator-supplied. Deployment on `main` keeps `namespace.yaml` in the pinned validation render, validates and combines it with the live NetworkPolicies before running full preflight, injects `ARIMA_BUILD_REVISION` (resolved API digest) into the temporary API ConfigMap, and strips `namespace.yaml` only from the temporary apply set. Never `kubectl apply` by hand (deploy command: CI section below).
- **SQLx is Postgres-only** (`default-features=false`, no `query!`). `sqlx::query` needs `SqlSafeStr`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- **jsonwebtoken** has exactly one crypto backend (`rust_crypto`); key constructors return `Result` — propagate, do not `unwrap` on production paths.
- **`api/openapi.yaml` is the contract.** The coverage script textually matches Rust `.route(...)` method+path only; it never starts the server and does not validate schemas. `/api/v1/accounts` remains documented without a Rust route.
- **Business routes omit `/api/v1`** in `.route(...)`; `main.rs` nests them under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`, `/metrics`) are top-level.
- **`scripts/db/verify-runtime-security.sql`** is the runtime ACL contract (direct and SET-reachable privileges for the runtime, outbox-worker and read-only AI roles), run by local bootstrap and `tests/test_tenant_rls.py`; companion `scripts/db/grant-runtime-privileges.sql`.
- **Database bootstrap order** (run once per database, via `scripts/dev-env-setup.sh` or `scripts/arima-rust.sh setup`): `bootstrap-roles.sql` creates the five roles → `alembic upgrade head` applies migrations → `grant-runtime-privileges.sql` applies DML grants → `verify-runtime-security.sql` asserts the ACL contract (run twice: after grants and after Rust tests). Never run migrations or grants against production.

## Implementation quick map (change type → mandatory follow-ups)

| You are changing… | You must also… |
|---|---|
| schema (`migrations/`) | add a new Alembic revision (single parent, tested downgrade); never edit applied ones; export `ARIMA_DB_RUNTIME_USER` when migrating (`0027`/`0029` fail closed without it) |
| grants / roles / SECURITY DEFINER functions | update `scripts/db/grant-runtime-privileges.sql` **and** keep `scripts/db/verify-runtime-security.sql` green (run via `tests/test_tenant_rls.py`) |
| `web/` assets | rebuild Rust (`include_str!` embeds them; a unit test asserts linkage) |
| a business route | follow the route-nesting rules above; describe it in `api/openapi.yaml`, run `check-openapi-coverage.sh`, add contract tests |
| money / inventory / payroll writes | follow Non-negotiable constraints (tenant scope, audit, immutability, exact `NUMERIC`) |
| anything doing external delivery | use the outbox; never hold a DB transaction across a network call |
| `k8s/staging/` manifests, staging workflow, or `staging-deploy-preflight.py` | the staging-manifest workflow path-filter catches it; update `tests/test_staging_deploy_preflight.py`; deploy only via the gated dispatch in the CI section |
| outbox worker env/behavior | update `docs/operations/outbox-worker.md` and the metrics grant list in the same change |

## Commands (repo root; use `--locked` for Cargo)

Do not run these locally when Docker/PostgreSQL is unavailable — use GitHub Actions instead.

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all                # fix formatting
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check     # verify formatting
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features   # needs ARIMA_DB_ADMIN_URL + RUST_DATABASE_URL; DB tests panic if unset
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
cargo test --manifest-path rust-api/Cargo.toml --locked <name-substring>
.venv/bin/pytest tests/test_health.py::test_liveness_endpoint   # pytest node ID; testpaths = tests/
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh             # needs RUST_DATABASE_URL as arima_runtime
bash scripts/qualification/test-outbox-worker.sh                 # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... ARIMA_DB_RUNTIME_USER=arima_runtime .venv/bin/alembic upgrade head   # run after bootstrap-roles.sql
.venv/bin/ruff check app migrations tests
.venv/bin/pytest
```

OpenCode shortcuts: `/arima-check`, `/arima-qualify`, `/arima-review` (defined in `opencode.json`; `arima-review` uses the `arima-reviewer` subagent, read-only).

## Local stack and routing

- Requires Docker Engine + Compose v2 or Podman with a Compose provider (scripts auto-detect Docker first, then Podman; override with `ARIMA_CONTAINER_RUNTIME=docker|podman`); the only Compose file is `.devcontainer/compose.yaml`, and bootstrap creates ignored `.devcontainer/.env` (mode 0600). Use `bash scripts/arima-rust.sh up` / `down`.
- `arima-rust.sh build|check|run` run via `compose exec app-1` — bring the stack up first; `setup|start|up` bring it up themselves.
- Two Rust API instances behind Nginx: direct `127.0.0.1:8000`, Nginx `127.0.0.1:8080`. Keep the `arima-postgres-data` volume; do not delete it to reset.
- Direct `cargo run` binds `PORT` (default 10000). Outbox worker is opt-in `outbox` Compose profile: needs `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS except loopback; no creds/query/fragment), `ARIMA_OUTBOX_WEBHOOK_SECRET` (>=32 chars).
- `dev-env-setup.sh` generates `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` in `.devcontainer/.env` (backfilling older files) and fails closed unless the password is >=32 URI-safe chars; `scripts/db/bootstrap-roles.sql` repeats the guard.
- `/metrics` is unauthenticated/internal-only (build identity, DB readiness/pool, HTTP series); local Nginx proxies it on loopback — any public ingress must explicitly exclude `/metrics`.

## Environment and tests

- Env contracts: `docs/operations/environment-variables.md`, `docs/operations/outbox-worker.md`; source reads are authoritative where docs lag. Auth is provider-agnostic OIDC: `ARIMA_OIDC_ISSUER` + `ARIMA_OIDC_AUDIENCE` validate tokens, `ARIMA_OIDC_JWKS_URL` is optional (discovery fallback from issuer), and `ARIMA_OIDC_CLIENT_ID` feeds `/app/config.json`; use only generic `ARIMA_OIDC_*` variables. The API starts without OIDC (protected requests fail closed), but exits at startup unless `RUST_DATABASE_URL` or `DATABASE_URL` is set. `ARIMA_DB_AI_URL` is optional; when unset, AI tool execution falls back to the main application pool.
- Rust DB-backed tests panic on missing env: direct DB fixtures need `ARIMA_DB_ADMIN_URL`; readiness/handler tests need `RUST_DATABASE_URL` (handler fixtures using `connect_pools` also need `ARIMA_DB_ADMIN_URL`). Outbox integration test skips when either `ARIMA_DB_ADMIN_URL` or `ARIMA_OUTBOX_DATABASE_URL` is unset — a green run without them does not cover the outbox; `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures.
- Python `pytest` skips DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` are unset; `ARIMA_REQUIRE_DB_TESTS=1` turns skips into failures and requires both variables at configure.
- `GET /health/ready` is `SELECT 1`; `/health/live` and `/health/startup` have no DB.

## CI and git discipline

- CI/CD runs on GitHub-hosted runners; qualification workflows pin their own runner image (check `runs-on:` in the workflow). No local Docker/Podman or test execution qualifies. Remote qualification: `gh workflow run arima-core-qualification.yml --ref <branch>`, then `gh run watch <run-id>`. Remote Redis cache qualification: `gh workflow run redis-qualification.yml --ref <branch>`. Remote PHP: `gh workflow run php-integration.yml --ref <branch>`.
- Container publishing: `.github/workflows/reusable-container-publish.yml` pushes to GHCR; `.github/workflows/reusable-container-publish-dockerhub.yml` pushes to Docker Hub (tags resolved by `.github/workflows/dockerhub-publish.yml`). Docker Hub needs `secrets.DOCKER_USER` / `secrets.DOCKER_PASSWORD`; never pass `-p` on `docker login` — pipe via `--password-stdin`.
- Staging deploy (ask first; `main` only): `gh workflow run kubernetes-staging-manifest-validation.yml --ref main -f deploy=true -f confirm=arima-staging [-f image-tag=<ghcr-tag>]` — requires the `staging` environment secret `KUBE_CONFIG_STAGING` and variable `STAGING_KUBE_CONTEXT`; the `confirm` input must be exactly `arima-staging` or the deploy job fails closed.
- `arima.code-workspace` tasks wrap the same commands; none verify local HEAD matches origin, so push first or you qualify a stale head (check drift: `git rev-list --count origin/main..<branch>`).
- `opencode.json` permissions: `git push *`, `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` all require **ask**; `cargo publish *` is **deny**. Ask before committing, force pushes, merges, or deployments.
- Git identity is already set (`nyeinpyaesone-ui` / `nyeinpyaesone-ui@users.noreply.github.com`); do not change it. Stage explicit paths and check `git diff --cached --stat`.
- `.pre-commit-config.yaml` is present (gitleaks, client-side secret scan); no `.git/hooks/pre-commit` is installed, so the local hook is not enforced. Server-side enforcement is `.github/workflows/secret-scan.yml` (checksum-pinned gitleaks full-history scan); make it a required check in branch protection.
- `.github/PULL_REQUEST_TEMPLATE.md` — use it for every PR; it covers migration impact, grant/security changes, OpenAPI coverage, tests, security/privacy impact, rollback path, and unimplemented scope.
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
- AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`); no MCP endpoint wired (only `/api/v1/ai/agent/runs` routes); `rust-api/src/ai_tools.rs` MCP scaffolding under `#[allow(dead_code)]` — keep markers and tests until an endpoint calls them. `arima_ai` (migration `0036_ai_least_privilege`) has only schema `USAGE` and column `SELECT(id, code, name, is_active)` on `suppliers`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (migration `0027_idempotency_retention`, no scheduler); runtime role has no `DELETE` on `idempotency_keys`; dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh`.
- `rust-clippy.yml` and `hadolint.yml` are GitHub template SARIF workflows, not gates: `ubuntu-latest`, upload-only (`continue-on-error`/`no-fail`). rust-clippy runs `cargo clippy` at the repo root, where there is no `Cargo.toml` (the crate lives in `rust-api/`), so it lints nothing; hadolint scans only `./Dockerfile`, not `Dockerfile.outbox-worker`. Never cite them as qualification evidence.
- `.ship/` and repo-root `audits/` hold ship-pipeline state (gates, audits, handoffs, `state.yml`; `progress.md` status log) — pipeline artifacts, not application code; the roadmap owns product status, not this directory. Current phase is 7 (provision), BLOCKED: 6 required checks not run (`ssh_key_only`, `firewall`, `services`, `timers`, `backup_restore_test`, `staging_reachable`) and 11 owner inputs required (cluster access/KUBE_CONFIG_STAGING secret, STAGING_KUBE_CONTEXT variable, real GHCR image digests, approved staging OIDC issuer, ARIMA_OIDC_CLIENT_ID, arima-api-secrets Secret, arima-outbox-worker-secrets Secret, approved NetworkPolicy configuration, backup destination, alert channel, external uptime target).

## Ponytail skill

Allowed at `lite` or `full` only, never `ultra`. It never overrides the Non-negotiable constraints above, SQLx safety, or the `#[allow(dead_code)]` rule (tested, not-yet-wired scaffolding only). Follow Ponytail-assisted changes with `/arima-review`.

## Key references

- `docs/development/CODING-STANDARDS.md` — coding standards (loaded via `opencode.json`)
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/DEVELOPER-GUIDE.md` — developer guide
- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — boundaries and accepted ADRs
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/operations/redis-best-practices.md` — optional non-authoritative Redis cache/streams policy and qualification
- `docs/operations/outbox-worker.md` — worker contract, metrics grant list, replay runbook
- `docs/operations/KUBERNETES-STAGING-PLAN.md` — staging topology and deploy authorization scope (ADR-011/ADR-014)
- `docs/operations/pre-deployment-runbook.md` — migration/role rollout and pre-deployment checks
- `docs/integration/API-CONTRACT.md` — Python/Rust parity contract

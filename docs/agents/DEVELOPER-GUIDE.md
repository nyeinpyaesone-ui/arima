# Developer guide

## Repository and runtime model

- `rust-api/` is the canonical Rust/Axum backend target.
- `app/` remains the Python/FastAPI compatibility and behavioral-parity reference until cutover approval.
- PostgreSQL is authoritative. `migrations/` and Alembic remain the single schema migration lineage; SQLx is the Rust data-access layer.
- The current repository is a modular monolith. Do not introduce a broker, microservices, Kubernetes or a frontend placeholder without an accepted requirement and architecture decision.
- `arima.code-workspace` tasks wrap the standard commands; none verify local HEAD matches origin, so push first or you qualify a stale head (check drift: `git rev-list --count origin/main..<branch>`).

## Local workspace

The Dev Container initializes local-only credentials in the ignored `.devcontainer/.env`. On the host:

```bash
bash scripts/dev-env-setup.sh --generate-env-only
```

Then reopen the repository in the Dev Container. Its post-create command runs:

```bash
bash scripts/dev-env-setup.sh --in-container
```

The bootstrap provisions separate local admin, runtime, migration, outbox-worker and read-only AI tool (`arima_ai`) roles, applies the existing Alembic migration lineage, applies least-privilege grants and runs Python/Rust qualification. It never targets a remote database. Bootstrap order: `scripts/db/bootstrap-roles.sql` creates the roles it defines (except `arima_admin`, bootstrap-only) → `alembic upgrade head` → `scripts/db/grant-runtime-privileges.sql` → `scripts/db/verify-runtime-security.sql` (run twice: after grants and after Rust tests). Do not delete the local credential file while retaining its PostgreSQL volume; restore the matching credential file instead.

The only Compose file is `.devcontainer/compose.yaml`. `arima-rust.sh build|check|run` run via `compose exec app-1` (bring the stack up first); `setup|start|up` bring it up themselves.

## Local git hooks

`.pre-commit-config.yaml` defines fast, fail-closed hooks that catch invariant violations before a commit leaves the machine. Install them once per clone or worktree:

```bash
pipx install pre-commit   # or: python3 -m pip install --user pre-commit
pre-commit install
pre-commit run --all-files
```

The pre-commit hook runs gitleaks on the staged diff plus local checks selected by changed paths:

- `rustfmt-check` — `cargo fmt --check` for `rust-api/` Rust changes.
- `openapi-coverage` — every registered Rust route has a documented OpenAPI operation.
- `release-metadata` — `rust-api/Cargo.toml` and `api/openapi.yaml` versions agree.
- `alembic-single-head` — `migrations/versions/` resolves to exactly one Alembic head.
- `container-promotion-gate` — regression test for the API/worker publish barrier.

These hooks are client-side convenience only; CI (qualification, secret scan, manifest validation) remains the enforcement point. Never bypass hooks with `--no-verify`; fix the failure instead. If a required tool is missing from a host, install the pinned toolchain or run the check inside the Dev Container.

## Rust validation

The repo-root command list (including the Rust fmt/clippy/test/build commands) is in [Commands](#commands).

The root `rust-toolchain.toml` pins the Rust toolchain; `rust-api/Cargo.lock` is committed and all qualification/build paths use locked dependency resolution.

## Commands

Repo-root commands; use `--locked` for Cargo. Do not run Docker/PostgreSQL-dependent commands locally when Docker/PostgreSQL is unavailable — use GitHub Actions instead.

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

## Change-type follow-ups

| You are changing… | You must also… |
|---|---|
| schema (`migrations/`) | add a new Alembic revision (single parent, tested downgrade); never edit applied ones; export `ARIMA_DB_RUNTIME_USER` when migrating (`0027`/`0029` fail closed without it) |
| grants / roles / SECURITY DEFINER functions | update `scripts/db/grant-runtime-privileges.sql` **and** keep `scripts/db/verify-runtime-security.sql` green (run via `tests/test_tenant_rls.py`) |
| `web/` assets | rebuild Rust (`include_str!` embeds them; a unit test asserts linkage) |
| a business route | follow the route-nesting rules (`docs/agents/CODING-STANDARDS.md`); describe it in `api/openapi.yaml`, run `scripts/qualification/check-openapi-coverage.sh`, add contract tests |
| money / inventory / payroll writes | follow the Non-negotiable constraints (tenant scope, audit, immutability, exact `NUMERIC`) — `docs/agents/ENGINEERING-PLAYBOOK.md` §2/§8 and `docs/agents/CODING-STANDARDS.md` |
| anything doing external delivery | use the outbox; never hold a DB transaction across a network call |
| `k8s/staging/` manifests, staging workflow, or `staging-deploy-preflight.py` | the staging-manifest workflow path-filter catches it; update `tests/test_staging_deploy_preflight.py`; deploy only via the gated dispatch in the CI section |
| outbox worker env/behavior | update `docs/software/operations/outbox-worker.md` and the metrics grant list in the same change |

## Local API and PostgreSQL

The Dev Container Compose stack starts the database and development workspace. Start the API inside the workspace with:

```bash
PORT=8000 RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo run --manifest-path rust-api/Cargo.toml --bin arima-api
```

The API binds to the configured `PORT` (default 10000); local development forwards port 8000. Readiness and authentication behavior are qualified by the CI workflow. OIDC-protected routes remain fail-closed until a valid issuer, audience and JWKS configuration is supplied. For the dual-instance Nginx topology, host ports, runner commands and database safety details, see the [local Rust runtime guide](local-runtime.md).

## Optional outbox worker

The outbox worker is a separate Rust process and an opt-in Compose profile. Configure a valid HTTPS receiver and provide the webhook secret through the shell/approved secret manager; do not store the webhook secret in the committed repository or generated local environment file.

```bash
docker compose --profile outbox --env-file .devcontainer/.env --file .devcontainer/compose.yaml up -d outbox-worker
```

The worker uses the dedicated `arima_outbox_worker` principal and PostgreSQL leased claims, fencing tokens, bounded retry, dead-letter state and signed delivery. Delivery is at least once: the receiver must deduplicate by the stable event/idempotency identifier. Code and disposable-database tests do not replace staging verification of the real receiver, replay handling, crash recovery or delivery SLOs. See [outbox operations](../software/operations/outbox-worker.md).

## Database and compatibility validation

- Keep Alembic as the only migration authority.
- Run migration upgrade/downgrade/upgrade against disposable PostgreSQL.
- Verify runtime, worker and read-only AI roles are non-superuser and `NOBYPASSRLS`; none may own protected business tables. The worker is limited to its documented outbox functions/tables, and the AI role has only the allowlisted supplier column `SELECT`.
- Test tenant isolation, permission denial, idempotency, duplicate delivery, transaction rollback and concurrency for sensitive operations.
- Run Python parity tests while the legacy runtime remains in scope.
- Never point local or CI qualification scripts at production.

## Change discipline

- Keep implementation on the existing scoped PR branch; avoid parallel branches for the same work.
- Preserve API contracts, tenant boundaries, financial invariants and migration history.
- Do not add dependencies or infrastructure merely to make the workspace appear more complete.
- Do not switch the production Dockerfile or the live Railway runtime until parity, security, staging, backup/restore, rollback, independent review and explicit cutover approval are complete.
- Never commit secrets, `.devcontainer/.env`, tokens, production dumps, build outputs or generated credentials.

## Pull-request evidence

Every change records its scope, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback approach and remaining gaps. Verify workflow status against the exact head SHA. Queued, skipped, startup-failed or stale-head workflows are not passing evidence.

## Test environment and skip/require semantics

- Rust DB-backed tests panic on missing env: direct DB fixtures need `ARIMA_DB_ADMIN_URL`; readiness/handler tests need `RUST_DATABASE_URL` (handler fixtures using `connect_pools` also need `ARIMA_DB_ADMIN_URL`).
- Outbox integration test skips when either `ARIMA_DB_ADMIN_URL` or `ARIMA_OUTBOX_DATABASE_URL` is unset — a green run without them does not cover the outbox; `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures.
- Python `pytest` skips DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` are unset; `ARIMA_REQUIRE_DB_TESTS=1` turns skips into failures and requires both variables at configure.

## Known traps (look present but are not)

- Error envelope `trace_id` is the normalized `x-request-id`; structured JSON logging default (`ARIMA_LOG_FORMAT=text` for text); no W3C `traceparent` or OpenTelemetry export.
- `/metrics` excludes outbox metrics (worker logs them); API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`); no MCP endpoint wired (only `/api/v1/ai/agent/runs` routes); `rust-api/src/ai_tools.rs` MCP scaffolding under `#[allow(dead_code)]` — keep markers and tests until an endpoint calls them. `arima_ai` (migration `0036_ai_least_privilege`) has only schema `USAGE` and column `SELECT(id, code, name, is_active)` on `suppliers`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (migration `0027_idempotency_retention`, no scheduler); runtime role has no `DELETE` on `idempotency_keys`; dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh`.
- `rust-clippy.yml` is a GitHub template SARIF workflow, not a gate: `ubuntu-latest`, upload-only (`continue-on-error`). It runs `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features`, so it lints the crate, but failures are only uploaded as SARIF instead of failing the workflow. `hadolint.yml` was removed. Never cite `rust-clippy.yml` as qualification evidence.
- `.ship/` and repo-root `audits/` hold ship-pipeline state (gates, audits, handoffs, `state.yml`; `progress.md` status log) — pipeline artifacts, not application code; the roadmap owns product status, not this directory.

## References

- [Target architecture](../software/architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure](../software/architecture/repository-structure.md)
- [Coding standards](CODING-STANDARDS.md)
- [API contract](../software/integration/API-CONTRACT.md)
- [Environment and secret contract](../software/operations/environment-variables.md)
- [v0.1.0 implementation roadmap](../software/operations/ERP-IMPLEMENTATION-ROADMAP.md)

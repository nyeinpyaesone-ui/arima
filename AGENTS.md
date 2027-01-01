# AGENTS.md — ARIMA Operations Platform

Compact, high-signal instructions for OpenCode sessions in this repo. `README.md` is orientation; `docs/agents/` owns engineering policy; `docs/software/user/` is end-user guidance. Historical audits, `.ship/` snapshots and release-evidence records do not override current source documents or qualify a newer commit.

## Source-of-truth order

- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` owns enterprise domain scope and requirements; `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` owns MVP scope, implementation order, status, blockers and acceptance evidence.
- `docs/software/architecture/` and its ADRs own technical boundaries and approved decisions.
- `docs/agents/ENGINEERING-PLAYBOOK.md` and `docs/agents/CODING-STANDARDS.md` own engineering execution and review policy.
- `README.md` is orientation only.

## Canonical stack (modular monolith)

- **Target architecture (ADR-018):** four logical layers (API, Application, Domain, Infrastructure) inside one Rust Core container; fourteen owned business modules (Identity, Organization, Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing, HR, CRM, Reporting, Integrations, Audit); four-container topology (Rust Core, PostgreSQL, outbox worker, frontend). Current file/table/permission/event ownership is in `docs/software/architecture/module-ownership.md`; do not write another module's tables directly (owner-module interface or versioned event) and do not create one container per module.
- `rust-api/` — bin-only Axum crate `arima-api` (`publish = false`, edition 2024). Canonical backend. `rust-api/src/bin/outbox-worker.rs` is a separate binary built by root `Dockerfile.outbox-worker`.
- `app/` — Python/FastAPI parity runtime, cutover roadmap-gated. Production on Railway runs the Python compatibility runtime from the root `Dockerfile`; Rust images are `rust-api/Dockerfile` and `Dockerfile.outbox-worker`. Do not switch production or the root `Dockerfile` to Rust before the roadmap cutover gates.
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!` at `/app/` for local development and packaged as a separate nginx container via `web/Dockerfile` (ADR-017), which reverse-proxies `/api/`, `/health/` and `/app/config.json` to `ARIMA_API_UPSTREAM`.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations. Redis is optional and non-authoritative (cache/coordination only); never financial/inventory truth, idempotency or durable outbox delivery.
- **API contract:** `api/openapi.yaml`. Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `rust-api/src/main.rs`; `/api/v1/me` and service routes (`/`, `/health/*`, `/app/*`, `/metrics`, `/robots.txt`) are top-level. Rules: `docs/software/integration/API-CONTRACT.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`.
- **AI boundary is proposal-only:** `/api/v1/ai/agent/runs` (GET/POST) and `GET /api/v1/ai/agent/runs/{run_id}`; proposals are restricted to an allowlisted set of draft operations and stored `PENDING_REVIEW` / `NOT_EXECUTED` — never call posting, payment, stock-mutation or journal APIs directly. The only allowlisted tool is read-only `procurement.search_suppliers` (`procurement.suppliers.read`, fixed arg schema, tenant-scoped); `rust-api/src/ai_tools.rs` MCP scaffolding is unwired `#[allow(dead_code)]` — keep markers and tests until an endpoint calls them. Tool reads use the separate `arima_ai` pool when `ARIMA_DB_AI_URL` is set (`rust-api/src/main.rs`), otherwise the main application pool; tenant context stays transaction-local on either connection. LLM provider settings use `ARIMA_LLM_*` (bounded sizes/timeouts, TLS-only remote, redirects disabled). `rust-api/src/db.rs` is unwired (`#[allow(dead_code)] mod db;`) — edits there have no runtime effect.
- **Handler database guard:** start business handlers with `domain::require_database(&state)` (cloned pool or contract `503 "database unavailable"`). `main()` resolves the pool from `RUST_DATABASE_URL` with `DATABASE_URL` fallback and fails at startup if missing/empty; integration tests accept the same fallback. `/api/v1/me` and service readiness/metrics probes match locally by design (optional DB); they do not call `require_database`.
- **Idempotency claims:** validate the header with `domain::require_idempotency_key(&headers, detail)` (wraps `domain::idempotency_key`; trimmed 8..=200 bytes per `api/openapi.yaml`; keep the route's existing `"Idempotency-Key required"`/`"valid Idempotency-Key required"` detail), then claim with `domain::claim_idempotency_or_replay(&mut tx, tenant_id, key, &request)` — it maps claim failures to `"idempotency conflict"` and returns the new id or the replay `Response`. Never use `let-else` with `unreachable!()` for an idempotency outcome; handlers use explicit `match` branches, `finance_ops.rs` internal helpers use `domain::claim_idempotency`, and `ai_agent.rs` matches `IdempotencyResult::{New, Replay}` directly.
- **Route registration is once-only per binary:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `outbox-worker.rs` has its own `/health/live` + `/health/ready` server (`ARIMA_OUTBOX_HEALTH_PORT`, default 10001), included in the coverage script's route scan. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

Toolchain: Rust `1.100.1` (`rust-toolchain.toml`, components `rustfmt` + `clippy`), Python `3.12.16` (`.python-version`). All commands run from the repo root. `rust-api/Cargo.lock` is committed; all Cargo build/test/qualification paths use `--locked`. The Dev Container stacks app-1/app-2/nginx behind PostgreSQL 17, invokes `scripts/dev-env-setup.sh --generate-env-only` as `initializeCommand` (host) and `--in-container` as `postCreateCommand`, and sets `ARIMA_REQUIRE_DB_TESTS=1` + `ARIMA_CONTAINER_RUNTIME=docker`.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. `build`, `check`, `run`, and `logs` execute via `compose exec` and need the stack already up; `setup`, `start`, and `up` bring it up themselves. DB-backed `cargo test` env requirements: `RUST_DATABASE_URL` (or `DATABASE_URL` fallback) for readiness/handler tests; `ARIMA_DB_ADMIN_URL` for direct-DB fixtures (`test_support.rs` `connect_pools()`, which panics without it); `ARIMA_OUTBOX_DATABASE_URL` for outbox tests (`tests/outbox_worker.rs` skips by default, fail-closed only when `ARIMA_REQUIRE_OUTBOX_TEST=1`, which also requires `ARIMA_DB_ADMIN_URL`). Pytest DB tests (`tests/conftest.py` `_require_database_url`) skip by default when `DATABASE_URL`/`RUST_DATABASE_URL` missing; they become failures only when `ARIMA_REQUIRE_DB_TESTS=1` is set. Default `.devcontainer/.env` sets `DATABASE_URL` to arima_runtime least-privilege URL which causes permission-denied failures in `test_tenant_rls.py` and `test_finance.py` unless `ARIMA_DB_ADMIN_URL` overrides it (see `dev-env-setup.sh:285-286`). `ARIMA_REQUIRE_OUTBOX_TEST=1` is rust/qualification only — pytest never reads it. Qualification: `scripts/qualification/run-rust-qualification.sh` (needs `RUST_DATABASE_URL` as `arima_runtime`) and `scripts/qualification/test-outbox-worker.sh` (needs `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`).

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman` (outside the Dev Container). Redis is an opt-in loopback profile: `scripts/arima-rust.sh redis-up|redis-check|redis-down`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, generated on the host by `scripts/dev-env-setup.sh --generate-env-only`, which refuses to run inside the container); do not remove the `arima-postgres-data` volume (destroys local DB state). If the persisted volume exists but `.devcontainer/.env` is missing, setup fails closed — restore the matching credential file instead. `.devcontainer/devcontainer.json` invokes `--generate-env-only` as `initializeCommand` and `--in-container` as `postCreateCommand`, and sets `ARIMA_REQUIRE_DB_TESTS=1` and `ARIMA_CONTAINER_RUNTIME=docker`.

**Rebasing local dev environment:** use `scripts/dev-env-rebase.sh` after pulling upstream changes to detect new required env vars, toolchain version changes, new migrations, or compose service changes. Verify its output carefully — it writes `TEMP_ENV_PLACEHOLDER` with random DB passwords into repo root (`scripts/dev-env-rebase.sh:133-134,178-179`), leaving that artifact as an untracked file (`.gitignore` does not cover `TEMP_ENV_PLACEHOLDER`); `--dry-run` only skips the backup copy; compose service extraction (`:277`) is broken and always prints empty services; `--generate-env-only` (`scripts/dev-env-setup.sh:226-229`) exits early without regenerating existing `.devcontainer/.env`; toolchain section (`:255-262`) only prints current versions, no comparison. Always cross-check with the source-of-truth docs and `scripts/dev-env-setup.sh` instead.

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
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`. It checks method+path coverage only, not schemas. `python3 scripts/qualification/validate-openapi.py` is the CI schema/contract check.
- CI gates the Python suite with `scripts/qualification/verify-pytest-results.py --junitxml <file> --forbid-skipped --require <nodeid>...` (critical finance/inventory/RLS/OpenAPI/migration tests listed in `arima-core-qualification.yml`); a plain green pytest run is not equivalent evidence.
- Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`).
- The crate is bin-only: `cargo clippy -D warnings` fails on unused `pub` items — not-yet-wired public scaffolding needs targeted `#[allow(dead_code)]` plus tests.

**Change-type gotchas:**

- `web/` assets are embedded with `include_str!`; rebuild/retest Rust after editing `web/` (a unit test asserts linkage). Rebuild the separate frontend image after editing `web/` or `web/nginx.conf.template`.
- `api/openapi.yaml` is embedded under `#[cfg(test)]` in `contract.rs`; rebuild/retest Rust after editing either (unit tests assert linkage/content).
- Schema change: add a new Alembic revision (single parent, tested downgrade; merge exceptions allowed, e.g. `0022_merge_supplier_invoice_guards.py` has two parents); keep revision ids ≤32 characters (`alembic_version.version_num` is `varchar(32)`) and update `tests/test_migration_lineage.py` (CI-required). Never edit applied migrations. Export `ARIMA_DB_RUNTIME_USER` when migrating — migrations `0020`, `0027`, and `0029` fail closed without it.
- Grants/roles/SECURITY DEFINER changes: re-run `scripts/db/grant-runtime-privileges.sql` after every schema migration (its header: `-- Run after every schema migration as the database bootstrap administrator.`); CI (`arima-core-qualification.yml` grants step) re-runs it after `alembic upgrade head`, but `scripts/dev-env-setup.sh:281` runs it once at bootstrap only. Keep `scripts/db/verify-runtime-security.sql` green (`tests/test_tenant_rls.py`). Also ensure migrations that add `SECURITY DEFINER` functions explicitly `GRANT EXECUTE` to `runtime_user`/`arima_outbox_worker`; `grant-runtime-privileges.sql:52` revokes `EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC` and does not auto-re-grant.
- Version bumps must update `rust-api/Cargo.toml` and `api/openapi.yaml` `info.version` together — `scripts/ci/verify-release-metadata.sh` runs as a pre-commit hook and CI gate.

## Local git hooks

`.pre-commit-config.yaml` defines fast, fail-closed hooks. Install once per clone or worktree:

```bash
pipx install pre-commit   # or: python3 -m pip install --user pre-commit
pre-commit install
pre-commit run --all-files
```

The hook runs gitleaks on the staged diff plus path-selected checks: `rustfmt-check` (`cargo fmt --check`), `openapi-coverage`, `release-metadata`, `alembic-single-head`, `container-promotion-gate`. Never bypass with `--no-verify`; fix the failure instead. If a required tool is missing, install the pinned toolchain or run the check inside the Dev Container. Hooks are client-side convenience; CI (qualification, secret scan, manifest validation) is the enforcement point.

## Remote-only execution (SSH)

When instructed not to run locally, or when local Docker/PostgreSQL is unavailable, run builds, tests, and qualification in a remote checkout over SSH. In this workspace `railway sandbox ssh --id <sandbox-id> -- '<command>'` is available; prefer it over `railway sandbox exec` for long commands because exec streams can drop. Verify the remote checkout's branch and commit (`git log -1`) before trusting results, keep remote credentials in a private remote env file rather than command arguments, and do not set up local PostgreSQL/Docker. Observing a skipped DB test or an unobserved remote output is not a passing result.

**Validation is CI-first:** the local host may have no Postgres, Docker or `.venv`, and local builds/tests in the shared `~/workspace/arima` checkout are forbidden (other sessions' uncommitted work lives there). Validate via GitHub Actions on a PR based on `main`, or in a remote checkout over SSH (`railway sandbox ssh --id <sandbox-id> -- '<command>'`; prefer it over `railway sandbox exec` for long commands). Verify the remote checkout's branch and commit (`git log -1`) before trusting results; keep remote credentials in a private remote env file; do not set up local PostgreSQL/Docker. A skipped DB test or an unobserved remote output is not a passing result.

## CI / delivery flow (ship)

- CI qualification: `.github/workflows/arima-core-qualification.yml` (GitHub-hosted `ubuntu-24.04`, digest-pinned Postgres:17 + Redis:7.4; PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI). `rust-clippy.yml` is upload-only SARIF (`continue-on-error`) — not a qualification gate. `claude-code-review.yml` is opt-in via `CLAUDE_CODE_REVIEW_ENABLED` and fails 401 until the Claude GitHub App is installed — not a qualification gate. Pin third-party actions to full commit SHAs; least-privilege permissions; no `pull_request_target`.
- Actions allowlist trap: repo Actions permissions are `selected` + `sha_pinning_required=true`; third-party actions **and their transitive dependencies** must be allowlisted (e.g. `oven-sh/setup-bun` for `anthropics/claude-code-action`) or the job fails during action resolution; repo-policy-broken runs end in `startup_failure` (not rerunnable via `gh run rerun` — close/reopen the PR).
- Release: push tag `v*.*.*` → `release.yml` (calls qualification + GHCR publish/attestations + Docker Hub version publish; GitHub Release waits for publish). Docker Hub dev channel (`dockerhub-publish.yml`) publishes on `main` push (`:<short-sha>`, `:latest`); version tags/dispatch publish `:<version>`. GHCR is the release path.
- Staging (Kubernetes, ADR-011/014): **manual only today**. Dispatch `kubernetes-staging-manifest-validation.yml` on `main` with `deploy=true`, `confirm=arima-staging`, `image-tag=<published tag>` (numeric, e.g. `0.2.0`; for dispatch the dispatched ref must equal the tagged commit; resolves to digests, re-scans before apply). `workflow_call` auto-deploy contract exists but `release.yml` does not call it. `KUBE_CONFIG_STAGING` is an explicit secret; requests outside `main` fail closed. Manifests `k8s/staging/`; preflight `scripts/operations/staging-deploy-preflight.py` (`tests/test_staging_deploy_preflight.py`).
- Production: explicit owner approval only — never auto-deploy. Never run hosted migrations from CI/bootstrap. `.ship/state.yml` owns ship phase/gate state — never hand-edit gate fields (use `gate_check.py`; recording owner sign-offs is allowed, never self-approve).
- Delivery flow index: `docs/software/operations/delivery-pipeline.md` (local dev → CI gates → release → staging → production); full workflow inventory: `docs/software/operations/github-actions.md`.

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` defines `/arima-check` (fmt→clippy→test→release builds→ruff/pytest), `/arima-qualify` (OpenAPI coverage + Rust + outbox scripts), `/arima-hooks`, `/arima-review` (delegates to the read-only `arima-reviewer` subagent), and loads `docs/agents/CODING-STANDARDS.md` as instructions. Permissions: `git push *` = ask (agent cannot push without user), `cargo publish *` = deny; `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask. Approval is per action, not blanket. Repo `opencode.json` adds only the local `everything` MCP server; `context7`, `github`, `railway`, `console`, `gemini-api-docs-mcp` come from the user's global config.

## Git discipline

- Multiple sessions share this repo via worktrees: check `git worktree list` and `git status` before committing; do work in a fresh worktree based on `origin/main` (this repo contains many stale worktrees/branches) — never switch or commit the shared checkout's branch while another session has dirtied it.
- The commit hook runs gitleaks on the staged diff plus rustfmt, OpenAPI coverage, release metadata, Alembic single-head, and container promotion gate; never bypass with `--no-verify` — CI secret-scan (`secret-scan.yml`, full history) is the enforced backstop.
- Merge only an exact head with green required CI (both `Rust compile and release build` and `Rust and PostgreSQL qualification` on `main` ruleset): first update the PR branch with the latest target branch, resolve conflicts, re-verify, and push — green checks on a superseded head do not qualify the merge.
- Workspace tasks/check commands do not verify HEAD matches origin; push first or confirm `git rev-list --count origin/main..<branch>` before treating a run as qualification evidence.

## Next steps (as of 2027-01-01 — verify live before acting)

- Open PRs **#185** (architecture/ship records), **#186** (frontend Alpine CVE fix), **#187** (versioned `.v1` domain events) are `CLEAN` with green checks; they await owner approval to merge. `main` ruleset requires both Rust checks on exact head.
- **Inventory stock-movement interface** is now PR **#188** (`refactor/inventory-stock-movement-interface`, commit `9c747117`): `inventory/stock_movements.rs::record_stock_movement` owns production `stock_movements` inserts; callers rewired in `inventory.rs`, `stock_ops.rs`, `fulfillment/{shipment,returns}.rs`, `procurement/goods_receipts.rs`, `pos_close.rs`. CI: compile/release, contract gates, secret scan green; qualification in progress at time of writing.
- **Module-ownership boundary PRs (new, CI running):** **#189** (`refactor/inventory-uom-ownership`) moves `units_of_measure`/`item_uom_conversions` handlers from `org_inventory_setup.rs` to `inventory::uom.rs` (Inventory-owned tables/routes unchanged). **#190** (`refactor/crm-customer-ownership`) moves `/crm/customers` master handlers from `commerce.rs` to `sales_crm.rs` (CRM-owned table/permission; route/SQL unchanged; credit tests mount `sales_crm::routes()`).
- Remaining cross-module direct-write gaps (see `docs/software/architecture/module-ownership.md`): fulfillment writes purchase-return tables owned by Procurement; HR/manufacturing/CRM duplicate `enqueue_outbox` writes to `integration_outbox` (Integrations-owned) — PR #187 adds the versioned registry but not a single owner enqueue interface; sales/finance still read/write across customer/order/inventory boundaries in places. Address with owner-module interfaces/events per slice, each with CI qualification.
- Ship pipeline: phases 0–7 gates pass locally in the architecture worktree; phase 8 blocked on branch/CI mismatch (needs `main`/PR) and phase 9 needs monitoring evidence (`alert_fires`, `error_review`, `metrics_tracked`, `backup_ok`, `docs_updated`, `next_queued`). Apply gates only via `gate_check.py`; track live state in `.ship/state.yml` / `.ship/handoffs/`.
- Open owner inputs before staging/production: OIDC config (`ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, `ARIMA_OIDC_CLIENT_ID`, redirect URI `{frontend}/app/`), outbox webhook target/secret (`ARIMA_OUTBOX_WEBHOOK_URL` still `https://example.invalid/arima-outbox`, `ARIMA_OUTBOX_WEBHOOK_SECRET`), `KUBE_CONFIG_STAGING` + `STAGING_KUBE_CONTEXT`, Railway free-plan 4-service limit blocking separate frontend deploy, and license/product-wedge decisions.
- Larger architecture work after interface slices: consolidate outbox enqueue behind an Integrations-owned interface, then Cargo workspace split (requires its own plan + remote qualification). Do not merge PRs or push protected changes without owner confirmation.

## Known traps

- Error envelope `trace_id` is the normalized `x-request-id`; there is no W3C `traceparent` or OpenTelemetry export. Structured JSON logging defaults on (`ARIMA_LOG_FORMAT=text` opts out).
- `/metrics` excludes outbox metrics (the worker logs them); the API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (no scheduler; runtime role has no `DELETE` on `idempotency_keys`). Dead-letter replay is `scripts/operations/requeue-outbox-dead-letter.sh`.
- Open verified finding in the Python parity runtime (`audits/verified.md`): `app/auth.py` `load_jwks(..., force_refresh=True)` on an unknown `kid` has no refresh cooldown, so crafted tokens can force outbound discovery/JWKS calls; do not copy that pattern into Rust or assume Python auth is DoS-hardened.
- Do not treat skipped DB/outbox tests, route-to-OpenAPI path coverage, or template workflows as evidence of schema conformance, integration behavior, or qualification.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`, `docs/software/architecture/module-ownership.md`, `docs/software/architecture/adr/ADR-018-fourteen-module-layered-architecture.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/operations/delivery-pipeline.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERSTAGING-PLAN.md`, `STAGING-DEPLOYMENT-CHECKLIST.md`.

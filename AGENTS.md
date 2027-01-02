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
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!` at `/app/` for local development and packaged as a separate nginx container via `web/Dockerfile` (ADR-017), which reverse-proxies `/api/`, `/health/` and `/app/config.json` to `ARIMA_API_UPSTREAM`. See **Frontend** below.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.
- **AI boundary is app-layer only:** allowlisted read-only tool calls (fixed arg schema, permission-checked, tenant-scoped); no MCP endpoint wired. The only allowlisted tool is `procurement.search_suppliers` (`procurement.suppliers.read`); `rust-api/src/ai_tools.rs` MCP scaffolding is not wired. `rust-api/src/db.rs` is unwired (`#[allow(dead_code)] mod db;` in `main.rs`): edits there have no runtime effect; the live pool reads `ARIMA_DB_AI_URL` directly in `main()`.
- **Handler DB guard nuance:** `main()` resolves the pool from `RUST_DATABASE_URL` with `DATABASE_URL` fallback and fails at startup if missing/empty; integration tests accept the same fallback. Business handlers must use `domain::require_database(&state)` (cloned pool or contract `503 "database unavailable"`). `/api/v1/me` and service readiness/metrics probes match locally by design (optional DB); they do not call `require_database`.
- **Idempotency claims:** validate the header with `domain::require_idempotency_key(&headers, detail)` (wraps `domain::idempotency_key`; trimmed 8..=200 bytes per `api/openapi.yaml`; keep the route's existing `"Idempotency-Key required"`/`"valid Idempotency-Key required"` detail), then claim with `domain::claim_idempotency_or_replay(&mut tx, tenant_id, key, &request)` — it maps claim failures to `"idempotency conflict"` and returns the new id or the replay `Response`. Never use `let-else` with `unreachable!()` for an idempotency outcome; handlers use explicit `match` branches, `finance_ops.rs` internal helpers use `domain::claim_idempotency`, and `ai_agent.rs` matches `IdempotencyResult::{New, Replay}` directly.
- **Outbox emit is canonical-only:** producers emit via `outbox::emit(tx, tenant, DomainEvent::…, aggregate_id, payload)` with `.v1` event variants (`domain_events.rs`). No string event literals / local `enqueue_outbox` wrappers remain (gap resolved 2027-01-02). Don't re-add them.
- **Route registration is once-only per binary:** register each method+path in exactly one module `routes()` merged in `rust-api/src/main.rs` — duplicates across merged routers clash at startup instead of shadowing. `outbox-worker.rs` has its own `/health/live` + `/health/ready` server (`ARIMA_OUTBOX_HEALTH_PORT`, default 10001), included in the coverage script's route scan. `grep -rn '"<path>"' rust-api/src` before adding a route.

## Local development

Toolchain: Rust `1.100.1` (`rust-toolchain.toml`, components `rustfmt` + `clippy`), Python `3.12.16` (`.python-version`). All commands run from the repo root. `rust-api/Cargo.lock` is committed; all Cargo build/test/qualification paths use `--locked`.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. `build`, `check`, `run`, and `logs` execute via `compose exec` and need the stack already up; `setup`, `start`, and `up` bring it up themselves. DB-backed `cargo test` env requirements: `RUST_DATABASE_URL` (or `DATABASE_URL` fallback) for readiness/handler tests. `ARIMA_DB_ADMIN_URL` for direct-DB fixtures (`test_support.rs` `connect_pools()`). `ARIMA_OUTBOX_DATABASE_URL` for outbox tests (`tests/outbox_worker.rs` skips by default, fail-closed only when `ARIMA_REQUIRE_OUTBOX_TEST=1`). Pytest DB tests (`tests/conftest.py` `_require_database_url`) skip by default when `DATABASE_URL`/`RUST_DATABASE_URL` missing; they become failures only when `ARIMA_REQUIRE_DB_TESTS=1` is set. Default `.devcontainer/.env` sets `DATABASE_URL` to arima_runtime least-privilege URL which causes permission-denied failures in `test_tenant_rls.py` and `test_finance.py` unless `ARIMA_DB_ADMIN_URL` overrides it (see `dev-env-setup.sh:285-286`). `ARIMA_REQUIRE_OUTBOX_TEST=1` is rust/qualification only — pytest never reads it.

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman` (outside the Dev Container). Redis is an opt-in loopback profile: `scripts/arima-rust.sh redis-up|redis-check|redis-down`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, generated on the host by `scripts/dev-env-setup.sh --generate-env-only`, which refuses to run inside the container); do not remove the `arima-postgres-data` volume (destroys local DB state). If the persisted volume exists but `.devcontainer/.env` is missing, setup fails closed — restore the matching credential file instead of generating new credentials. `.devcontainer/devcontainer.json` invokes `--generate-env-only` as `initializeCommand` and `--in-container` as `postCreateCommand`, and sets `ARIMA_REQUIRE_DB_TESTS=1` and `ARIMA_CONTAINER_RUNTIME=docker`.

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
- `scripts/qualification/check-openapi-coverage.sh` matches every `.route("...")` literal under `rust-api/src` (including tests) against `api/openapi.yaml` — never add fake routes in test modules; use `.fallback()`. It checks method+path coverage only, not schemas.
- Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`).
- `cargo clippy -D warnings` fails on unused `pub` items because the crate is bin-only — not-yet-wired public scaffolding needs targeted `#[allow(dead_code)]` plus tests.

**Change-type gotchas:**

- `web/` assets are embedded with `include_str!`; rebuild/retest Rust after editing `web/` (a unit test asserts linkage). Rebuild the separate frontend image after editing `web/` or `web/nginx.conf.template`.
- Schema change: add a new Alembic revision (single parent, tested downgrade; merge exceptions allowed, e.g. `0022_merge_supplier_invoice_guards.py` has two parents); never edit applied migrations. Export `ARIMA_DB_RUNTIME_USER` when migrating — migrations `0020`, `0027`, and `0029` fail closed without it; `0034_budget_cycle_mediators.py:228` hardcodes `TO arima_runtime` literal (not env-dependent).
- Grants/roles/SECURITY DEFINER changes: re-run `scripts/db/grant-runtime-privileges.sql` after every schema migration (its header: `-- Run after every schema migration as the database bootstrap administrator.`); CI (`arima-core-qualification.yml` grants step) re-runs it after `alembic upgrade head`, but `scripts/dev-env-setup.sh:281` runs it once at bootstrap only. Keep `scripts/db/verify-runtime-security.sql` green (`tests/test_tenant_rls.py`). Also ensure migrations that add `SECURITY DEFINER` functions explicitly `GRANT EXECUTE` to `runtime_user`/`arima_outbox_worker`; `grant-runtime-privileges.sql:52` revokes `EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC` and does not auto-re-grant.
- Version bumps must update `rust-api/Cargo.toml` and `api/openapi.yaml` `info.version` together — `scripts/ci/verify-release-metadata.sh` runs as a pre-commit hook and CI gate.

## Remote-only execution (SSH / Railway sandbox)

Owner directive (2026-12-29): **never run builds/tests/qualification locally** — run everything remotely. The Railway sandbox recipe below is verified; GitHub-hosted CI (`.github/workflows/arima-core-qualification.yml`) is the compiler of record when a real build signal is required. Do not merge on a superseded head — both required checks must be green on the exact PR head (ruleset GH013 blocks direct pushes to `main`; PRs are mandatory).

Verified sandbox flow (2 cores / ~1 GB RAM — tiny; plan for slow links and 90-min idle destroy):

- Provision with `railway sandbox create --json` (or `--checkpoint`); operate via `railway sandbox ssh --id <id> -- '<command>'` (prefer over `exec` for long commands). Isolated egress-only networking; DNS/TLS drops are transient — retry, don't poll. Name your session with `RAILWAY_CALLER`/`RAILWAY_AGENT_SESSION`.
- Repo transfer: push to a PR branch, or `git bundle create` on the host + `scp`/`ssh` copy + `git clone /tmp/x.bundle /work/repo` when the branch isn't pushed yet. Verify `git log -1` matches the intended commit before trusting results.
- PostgreSQL: `apt install postgresql`; `su postgres -c "createuser -s root"` (peer auth — mise Python under `/root` is unreachable by the `postgres` user); `DATABASE_URL=postgresql+psycopg://root@/arima`; export `ARIMA_DB_RUNTIME_USER=arima_runtime`; run `alembic upgrade head` as root. Head = `0038_erp_crm_mfg_ext`.
- Alembic needs the **full** `requirements.txt` installed into a venv (`env.py` imports `app.models Base`), and the host's umask may be `077` — `chmod -R o+rX /work/venv /work/repo` first or peer users get "bad interpreter: Permission denied".
- Rust build: `CARGO_PROFILE_DEV_DEBUG=line-tables-only` + `mold` linker keeps links to minutes (~35 min otherwise); `setsid nohup … > /tmp/run.log 2>&1 &` for long builds (SSH streams drop); log file is the evidence. Never parallel cargo builds (target-dir lock).
- GitHub API TLS from this host breaks intermittently (`dial tcp …:443 timeout`). Workaround: CONNECT proxy inside the sandbox (allowlist: api.github.com, github.com, results-receiver.actions.githubusercontent.com, uploads.github.com, codeload.github.com, raw.githubusercontent.com) + `railway sandbox forward --id <id> --strict 18443:18443` + `HTTPS_PROXY=http://127.0.0.1:18443`. `pkill -f <name>` kills the wrapper (exit 255); verify with curl before trusting `gh`. Watch out: leaving `ssh -L` orphans holds the port.
- Save a checkpoint (`railway sandbox checkpoint create`) when green; idle destroy wipes the sandbox.

Never set up local PostgreSQL/Docker to bypass this; an observed skipped DB test or unobserved remote output is not a passing result.

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` loads `docs/agents/CODING-STANDARDS.md` as instructions, defines `/arima-check` (fmt→clippy→test→release builds→ruff/pytest), `/arima-qualify` (OpenAPI coverage + Rust + outbox scripts), `/arima-review` (`arima-reviewer` read-only agent), and sets all shell actions (`git push *`, `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *`, `cargo publish *`) = allow (unrestricted per-action).

## CI / delivery flow (ship)

- CI qualification: `.github/workflows/arima-core-qualification.yml` (GitHub-hosted `ubuntu-24.04`, digest-pinned Postgres:17 + Redis:7.4; PR trigger targets `main` only, so PRs to other bases get no Rust qualification CI). `rust-clippy.yml` is upload-only SARIF (`continue-on-error`) — not a qualification gate. Pin third-party actions to full commit SHAs; least-privilege permissions; no `pull_request_target`.
- Actions allowlist trap: repo Actions permissions are `selected` + `sha_pinning_required=true`; third-party actions **and their transitive dependencies** must be allowlisted (e.g. `oven-sh/setup-bun` for `anthropics/claude-code-action`) or the job fails during action resolution; repo-policy-broken runs end in `startup_failure` (not rerunnable via `gh run rerun` — close/reopen the PR).
- Release: push tag `v*.*.*` → `release.yml` (calls qualification + GHCR publish/attestations + Docker Hub version publish; GitHub Release waits for publish). Docker Hub dev channel (`dockerhub-publish.yml`) publishes on `main` push (`:<short-sha>`, `:latest`) and dispatch with an existing tag (`:<version>`). GHCR is the release path.
- Staging (Kubernetes, ADR-011/014): **manual only today**. Dispatch `kubernetes-staging-manifest-validation.yml` on `main` with `deploy=true`, `confirm=arima-staging`, `image-tag=<published tag>` (resolves to digests, re-scans before apply). `workflow_call` auto-deploy contract exists but `release.yml` does not call it. `KUBE_CONFIG_STAGING` is an explicit secret; requests outside `main` fail closed. Manifests `k8s/staging/`; preflight `scripts/operations/staging-deploy-preflight.py` (`tests/test_staging_deploy_preflight.py`).
- Production: explicit owner approval only — never auto-deploy. Never run hosted migrations from CI/bootstrap.
- Delivery flow index: `docs/software/operations/delivery-pipeline.md` (local dev → CI gates → release → staging → production). `.ship/state.yml` owns ship phase/gate state — never hand-edit gate fields.

## Git discipline

- Multiple sessions may share this repo via worktrees: run `git worktree list` and `git status` before committing, and do your work in your own worktree (`git worktree add`) — do not switch or commit the shared checkout's branch while another session has dirtied it.
- `.pre-commit-config.yaml` hooks run gitleaks on the staged diff plus rustfmt, OpenAPI coverage, release metadata, Alembic single-head, and container promotion gate; never bypass with `--no-verify` — CI secret-scan (`secret-scan.yml`, full history) is the enforced backstop.
- Merge only an exact head with green required CI: first update the PR branch with the latest target branch, resolve conflicts, re-verify, and push — green checks on a superseded head do not qualify the merge.
- Workspace tasks/check commands do not verify HEAD matches origin; push first or confirm `git rev-list --count origin/main..<branch>` before treating a run as qualification evidence.

## Known traps

- Error envelope `trace_id` is the normalized `x-request-id`; there is no W3C `traceparent` or OpenTelemetry export. Structured JSON logging defaults on (`ARIMA_LOG_FORMAT=text` opts out).
- `/metrics` excludes outbox metrics (the worker logs them); the API runtime role has no `EXECUTE` on `arima_outbox_metrics()`.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (no scheduler; runtime role has no `DELETE` on `idempotency_keys`). Dead-letter replay is `scripts/operations/requeue-outbox-dead-letter.sh`.
- Mechanical module splits shipped uncompilable code twice (`18b3d8e` → repair `e4f6fe7..59c83d5`): after any split, `grep -rn '<handler>' rust-api/src/` for orphans; CI qualification is the only compiler.
- No contract-only OpenAPI operations remain: `/api/v1/accounts` (GET+POST) is implemented in Rust (`finance.rs`, cursor-paginated by `code`; `normal_balance` derived from `account_type`); the fuller chart-of-accounts resource remains `/api/v1/accounting/accounts`. New API work goes in Rust; do not port parity paths by hand.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`, `docs/software/architecture/module-ownership.md`, `docs/software/architecture/adr/ADR-018-fourteen-module-layered-architecture.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.
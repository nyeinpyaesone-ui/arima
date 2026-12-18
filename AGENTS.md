# AGENTS.md — ARIMA Operations Platform

Compact repository instructions. The root `README.md` is an orientation page only; it is not an engineering policy source. Detailed contributor and agent rules live in this file and `docs/`, with lifecycle/review standards in `docs/development/ENGINEERING-PLAYBOOK.md`. End-user instructions live in `docs/user/` and must not be used as substitutes for engineering or operational procedures.

## Architecture (v0.1.0 MVP target)

- **Rust (Axum/Tokio/SQLx)** in `rust-api/` (crate `arima-api`, edition 2024) is the canonical backend; toolchain pinned by `rust-toolchain.toml` (1.100.1, rustfmt + clippy).
- One module per domain under `rust-api/src/`; `main.rs` = composition root. Outbox worker = `rust-api/src/bin/outbox-worker.rs`.
- `web/` (vanilla HTML/CSS/JS) embedded via `include_str!` in `main.rs`, served at `/app/` — **rebuild Rust after edits** (a test asserts asset linkage).
- `app/` (Python/FastAPI) = compatibility/parity reference until cutover gates pass. Root `Dockerfile` stays Python for production on Railway (`ARIMA Ops / production`).
- `integrations/php-client/` = separate PHP 8.5 Composer package (HTTP client only); tested by path-filtered `php-integration.yml` via `composer update` (no committed lockfile) + `composer install` + `composer test` inside that directory.
- **Modular monolith only** — no services, broker, K8s, frontend tree, or single-crate→workspace/module-crate split without accepted ADR. ADR-009/010 Accepted for v0.1.0; ADR-011 (K8s staging) uses inert placeholders.
- **PostgreSQL authoritative**. `migrations/` (Alembic) = single schema lineage (head `0026_supplier_advances_force_rls`). Never rename/reorder/edit applied revisions. `supabase/migrations/` = separate Supabase CLI lineage for auth/RLS — do not confuse or reapply hosted migrations.
- `api/openapi.yaml` = OpenAPI contract. Every `.route(...)` needs matching method+path+operation. Coverage script `scripts/qualification/check-openapi-coverage.sh` (needs python3) parses `.route(...)` calls textually in `rust-api/src` and fails on any undocumented method+path — it never starts the server, and its scope is **method+path only**: no schema-validation test exists, so a green gate does not prove spec↔handler shape parity. The reverse is not checked either: `/api/v1/accounts` is documented in the spec but has no Rust route.
- SQLx 0.9: `sqlx::query` requires `SqlSafeStr` — dynamic SQL only via audited `sqlx::AssertSqlSafe(...)` with branch-selected identifiers, all values bound as parameters. Postgres-only (`default-features=false`; no `query!` macros).
- jsonwebtoken 12: exactly one crypto backend (`rust_crypto` here); `from_secret`/key constructors return `Result` — propagate, don't unwrap on production paths.

## Commands (run from repo root, use `--locked`)

```bash
# Rust fmt/clippy/test/build
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

# Single tests
cargo test --manifest-path rust-api/Cargo.toml --locked <name-substring>
.venv/bin/pytest tests/test_health.py::test_liveness_endpoint   # node id; testpaths = tests/

# Qualification (need DB/env)
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh      # needs RUST_DATABASE_URL, psql, pg_isready
bash scripts/qualification/test-outbox-worker.sh          # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head

# Python parity (use .venv from bootstrap)
.venv/bin/ruff check app migrations tests                 # every repo .py lives under these three dirs
.venv/bin/pytest

# Dev Container workflow
bash scripts/arima-rust.sh setup     # credentials, DB, migrations, checks
bash scripts/arima-rust.sh build     # release binary
bash scripts/arima-rust.sh check     # fmt, clippy, DB-backed tests
bash scripts/arima-rust.sh up        # setup + build + start both APIs behind Nginx
bash scripts/arima-rust.sh logs      # follow API + Nginx logs
bash scripts/arima-rust.sh down      # stop, preserve PG volume
```

- `arima-rust.sh` `build`/`check`/`run` only `compose exec app-1` — the Compose stack must be up first; `setup`/`start`/`up` bring it up themselves (`prepare` → `compose up -d app-1 app-2 nginx`).
- CI's Compose smoke runs `dev-env-setup.sh --in-container --skip-rust-checks` so the containerized run doesn't re-run cargo fmt/clippy/test that the workflow's dedicated Rust jobs/steps cover.

## Local Stack

- Requires Docker Engine + Compose v2. Bootstrap creates `.devcontainer/.env`.
- Host: `bash scripts/dev-env-setup.sh --generate-env-only` → open in Dev Container (`postCreateCommand` runs `--in-container`).
- Topology: 2 Rust API instances behind Nginx (least-conn, passive failover). API direct `127.0.0.1:8000`, Nginx `127.0.0.1:8080`. Both share PG (no per-process state). **Do not remove `arima-postgres-data` volume to reset.**
- Direct `cargo run` binds `PORT` (default 10000) → preview at `localhost:10000/app/` vs `localhost:8080/app/` via Compose/Nginx.
- Outbox worker = opt-in via `outbox` Compose profile; needs `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS, no creds/query/fragment), `ARIMA_OUTBOX_WEBHOOK_SECRET` (≥32 chars).

## Route Mounting

- REST resources under `/api/v1`. Business routes declared **without** `/api/v1` in `.route(...)`; `main.rs` nests all business routers under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) top-level. Preview registered as `/app/` but spec path = `/app` (no trailing slash).
- OpenAPI documents business paths **with** `/api/v1` prefix; coverage script accepts either.

## Environment

| Var | Purpose |
|-----|---------|
| `RUST_DATABASE_URL` (or `DATABASE_URL`) | Rust API DB |
| `MIGRATION_DATABASE_URL` | Alembic |
| `ARIMA_OUTBOX_DATABASE_URL` | Outbox worker |
| `ARIMA_DB_ADMIN_URL` | Rust DB-backed tests (admin) |
| `SUPABASE_URL` / `ARIMA_OIDC_ISSUER` | OIDC issuer |
| `ARIMA_OIDC_AUDIENCE` | OIDC audience (default `authenticated`) |
| `ARIMA_OIDC_TENANT_CLAIM` | Tenant claim (default `tenant_id`) |
| `PORT` | Bind port (default 10000) |

- API starts without OIDC; protected requests fail closed.
- Supabase tenant-claim hook (disabled locally): trusted admin provisions `public.arima_tenant_memberships` + `auth.users.raw_app_meta_data.active_tenant_id`; memberships keyed by `(auth_user_id, tenant_id)`, only `status='active'` selected; never use `user_metadata`; missing/malformed/suspended/revoked/unknown membership → token issuance fails closed. Hook emits only `tenant_id` (UUID); permissions resolved from API's DB after issuer/subject/tenant verification.

## Testing

- **Rust DB-backed tests panic (`NotPresent`) without env vars** — environment failure, not code failure. Exception: the outbox integration test (below) skips instead of panicking.
  - Unit tests: `ARIMA_DB_ADMIN_URL`
  - Readiness/handler tests: `RUST_DATABASE_URL`
  - Outbox integration (`rust-api/tests/outbox_worker.rs`): `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL` — **skips with a print, does not fail**, when unset; green `cargo test` without them ≠ outbox covered
  - `GET /health/ready` = `SELECT 1`; `GET /health/live` = no DB
- Python `pytest` **skips** (not fails) DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` unset (`tests/conftest.py`) — a bare green run proves only unit tests.
- Passing Rust health/auth slice test ≠ full backend parity. Parity = Python suite + CI PG-backed readiness + Dev Container Compose smoke.
- Qualification entrypoints: `scripts/qualification/` (wired by `.github/workflows/`). CI applies full Alembic up/down/up, verifies head `0026_supplier_advances_force_rls`. Recovery smoke compares restored vs source revision dynamically.

## Git & CI Discipline

- `main` ruleset (`gh api repos/…/arima/rulesets`): PR required, **0 approvals**, required checks = `Rust compile and release build` + `Rust and PostgreSQL qualification`, `bypass_actors: []`, but **`enforcement: disabled` as of 2026-12-17** — PRs are not currently gated. Re-check enforcement via the API before assuming a ruleset will block a direct push.
- Core qualification triggers on PRs to `main`/`arima`, pushes to `main`/`arima`, merge groups, manual dispatch, and `workflow_call` from the release workflow. Green run on stale head proves nothing for new head.
- CI reads pinned versions from tracked manifests instead of inline copies: `rust-toolchain.toml` via `scripts/ci/install-rust-toolchain.sh`, `.python-version` via `actions/setup-python`, and Cargo/OpenAPI version parity via `scripts/ci/verify-release-metadata.sh`. Do not re-hardcode versions in workflows.
- Release qualification calls `arima-core-qualification.yml` via `workflow_call` with `version`/`release-artifacts` inputs; that workflow uploads binaries and image tarballs only for the caller. Keep the PR/push job names (`Rust compile and release build`, `Rust and PostgreSQL qualification`) stable because the `main` ruleset requires them.
- GHCR publishing is centralized in `reusable-container-publish.yml`; the core `publish-images` job calls it only on `push` to `main` after both required jobs pass, and release `docker-publish` calls it for versioned tags. Both call sites must grant `packages: write` at the reusable-call boundary. PR validation builds all three container images (root Python runtime, Rust API, outbox worker) and verifies their non-root runtime invariants without logging in or pushing. The reusable publisher rejects tags outside the current repository's `arima-rust-api`/`arima-outbox-worker` GHCR paths and re-inspects every pushed tag to confirm it resolves to the reported digest.
- `supabase-rls-acl-qualification.yml` and `supabase-tenant-hook-qualification.yml` both call `reusable-supabase-disposable-postgres.yml` with a script path strictly validated as a regular, non-symlink file matching `^scripts/qualification/[A-Za-z0-9][A-Za-z0-9._-]*\.sh$`.
- Do not add `ref:` to a reusable workflow's `actions/checkout`: CodeQL's `actions/cache-poisoning` model treats any `actions/checkout` with a `ref` inside a `workflow_call` workflow as an untrusted checkout, and a dispatch-triggered caller can write the default-branch cache scope. Reusable workflows check out the run's event ref, so release `workflow_dispatch` must target the tag ref (`gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`); `release.yml` validates the tag pattern and dispatch ref before checking out `refs/tags/<validated tag>`.
- Git identity (`user.name`/`user.email`) is **unset on this box** — ask the user for values before committing; never invent them. `gpg` is not installed, so do not assume commits can be signed. When an identity is supplied, prefer a GitHub `…@users.noreply.github.com` address.
- Work in clean worktree/branch off `origin/main`; stage explicit paths only; check `git diff --cached --stat` — never sweep unrelated changes.
- Workflow hygiene (all `.github/workflows/*`): explicit least-privilege `permissions` (top-level `contents: read` everywhere; job-level elevation only for GHCR/release writes, and the k8s manifest check adds `packages: read`), third-party actions SHA-pinned, container images in workflows/scripts/Dockerfiles/Compose digest-pinned (`tag@sha256:...`), no `pull_request_target`, only `secrets.GITHUB_TOKEN` (no custom/org secrets) — the sole exception is the `environment: staging`-gated deploy job's `KUBE_CONFIG_STAGING` secret and `STAGING_KUBE_CONTEXT` variable — and no `${{ }}` inside `run:` (hoist interpolations into `env:`). Keep it that way.
- `release.yml` is the by-design exception: tag/dispatch-triggered, with job-level `contents: write` (release creation) and `packages: write` (GHCR push) only — the workflow default stays `contents: read`. Its qualification job calls the core workflow, so it also grants `packages: write` at the call boundary to satisfy that workflow's `publish-images` job.
- Never embed real private keys/tokens in tests/fixtures or workflows; generate ephemeral credentials in-workflow. (`#[cfg(test)] TEST_OIDC_PRIVATE_KEY` in `auth.rs` is a known test-only signing fixture, not a real credential — don't "fix" it and don't copy the pattern for real secrets.)
- CI installs a pinned, checksum-verified `actionlint` release in the required `rust-compile` job and lints every `.github/workflows/*.yml` file with `shellcheck`; fix warnings rather than suppressing them. Local workflow linting remains partial: `bash -n` and `shellcheck` work, but `actionlint`, `yamllint`, and PyYAML are not guaranteed system tools — this dev box is **aarch64**, so fetch `*_linux_arm64` assets (x86-64 binaries die here with `Illegal instruction`).

## PR & Branch Inspection (this box)

- `gh` is authenticated here (`nyeinpyaesone-ui`, scopes `repo`, `read:org`, `gist`, `admin:public_key` — **no `workflow`**), but `api.github.com` HTTPS is flaky on this box: `gh`/plain `curl` can fail with `TLS handshake timeout` while `curl -4 https://api.github.com/zen` succeeds (no IPv6 route). Retry before calling the API down, and never read an API failure as "PR missing" — git is the source of truth for refs.
- The repo-local GitHub MCP declaration in `opencode.json` is not active in this environment (`GITHUB_TOKEN` unset, no MCP tools exposed). Use `gh` and git instead.
- A `refs/pull/<N>/head` ref exists for closed and merged PRs too: refs prove the number exists, not that the PR is open. Use `gh pr list --state all --limit 200` for state.
- SSH config maps `github.com` to `~/.ssh/yex` (not `/root/.ssh` or an `id_ed25519` default). Verify with `ssh -G github.com | grep -E 'identityfile|user'` before debugging auth failures.
- Local/tracking branches: `git branch -vv`; remote branches: `git branch -r` (`origin/*`).
- PR heads: `git ls-remote --refs origin 'refs/pull/*/head' | sort -k2 -V`. Refs also exist for closed/merged PRs, so a ref does not prove a PR is open.
- Never check out a PR into a dirty tree. Fetch + isolated worktree: `git fetch origin pull/<PR>/head:pr-<PR> && git worktree add --detach /tmp/opencode/arima-pr-<PR> pr-<PR>`. Bulk: `git fetch origin '+refs/pull/*/head:refs/remotes/origin/pr/*'` then `git worktree add --detach /tmp/opencode/arima-prs/pr-<N> refs/remotes/origin/pr/<N>`; remove with `git worktree remove <path>` (or `rm -rf` the dir + `git worktree prune`).
- Old PR branches drift: `git diff origin/main...pr-<PR>` shows stale-base noise. Check `git rev-list --count origin/main..pr-<PR>` first; `0` means the PR has no unique commits left.

## Constraints (Non-Negotiable)

- Financial/inventory writes: tenant-scoped, permission-checked, idempotent, audited **in same transaction**; posted journals, stock movements, audit records **immutable**.
- Tenant context: transaction-local via `set_config('app.tenant_id', ...)` — no session-persistent tenant state with pooled connections.
- Outbox delivery: at-least-once; destination dedupes on `Idempotency-Key` / `X-Arima-Event-Id`. Webhook credentials in secret manager (`ARIMA_OUTBOX_WEBHOOK_SECRET` ≥32 chars), never in `.devcontainer/.env`.
- Outbox worker: independent Rust process; reads via `arima_outbox_*` DB functions; signs short-lived HS256 JWT in `X-Arima-Delivery-Token`; max in-flight deliveries default 8, configurable 1–32 via `ARIMA_OUTBOX_MAX_IN_FLIGHT`; lease (default 60s, min 30s) > 10s HTTP timeout. Webhook URL must be HTTPS except loopback development.
- Money/quantities: exact decimal (`NUMERIC`) end-to-end — **never float** for ledger/stock.
- SHA-256 hex digests: zero-padded 64-char lowercase hex (`{:02x}` per byte) — encoding changes silently break idempotency replay and signed payload claims.

## Known gaps vs the engineering plan (verified 2026-12-15)

Facts that *look* present but aren't — re-verify before relying on them; `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` owns the broader gap register, but its implementation-status rows (and `repository-structure.md`'s worker notes) predate the outbox worker and `web/` — trust code/CI.

- Error envelope carries `trace_id` (`rust-api/src/contract.rs`), but nothing populates it — no request-id/correlation middleware exists anywhere, and `tracing-subscriber` runs with `fmt` only (no `json` feature). Don't assume structured logs or working correlation IDs.
- Health = `/health/live` + `/health/ready` only (`main.rs:156-157`): no `/health/startup`, no `/metrics` route, and health responses lack version/build digest (root `GET /` returns only `name`, `version`, and `status`). Outbox metrics exist as `arima_outbox_metrics()`, logged by the worker each cycle (`outbox-worker.rs:169-184`); the runtime role is denied `EXECUTE` (`verify-runtime-security.sql:101`), so an API `/metrics` cannot call it.
- AI boundary (`rust-api/src/ai_agent.rs`) is app-layer only: operation allowlist + `ai_agent_runs` audit exist, but no provenance tag, and `scripts/db/grant-runtime-privileges.sql` grants blanket DML with no `journal_entries` carve-out — "policy says AI can't write, DB role can" currently holds.
- `idempotency_keys` (migration `0001`) has a `created_at` index but no TTL/pruning anywhere. Dead-letter creation is tested (`rust-api/tests/outbox_worker.rs:74`); `docs/operations/outbox-worker.md:57-111` documents an audited operator-only SQL requeue (runtime API role must not expose it), but no automated replay script/test exists and the `integrations.outbox.reconcile` permission from migration `0020` is unused.
- Dependency advisory scanning now exists in `dependency-security.yml` (pinned `cargo-audit` on `rust-api/Cargo.lock` and `cargo-deny check advisories` on `rust-api/Cargo.toml`), plus GitHub Dependency Review on PRs. There is still no container-image vulnerability scan (no trivy). `reusable-container-publish.yml` attaches SBOM and provenance attestations, validates GHCR tag scope, verifies pushed tags resolve to the reported digests, and exposes digest outputs; however callers do not yet consume those outputs in a release manifest or release notes, and release publication still moves `:latest` with `make_latest: true`.

## Key References

- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — target blueprint, boundaries, cutover gates
- `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` — maintained v0.1.0 checklist; historical PR #11/#41 "current" checkpoints are stale and some checkboxes lag code — verify against repo/CI (`MASTER-`/`REMAINING-IMPLEMENTATION-PLAN.md` are retired snapshots)
- `docs/architecture/repository-structure.md` — repo structure, module boundaries
- `docs/integration/API-CONTRACT.md` — Python-vs-Rust parity contract
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/CODING-STANDARDS.md` — coding standards
- `docs/development/DEVELOPER-GUIDE.md` — developer guide
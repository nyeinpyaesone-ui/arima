# AGENTS.md — ARIMA Operations Platform

Compact repo guidance. Detailed rules live in `README*`, `docs/` (lifecycle/review: `docs/development/ENGINEERING-PLAYBOOK.md`), and global workspace standards (`~/.config/opencode/AGENTS.md`).

## Architecture (v0.1.0 MVP target)

- **Rust (Axum/Tokio/SQLx)** in `rust-api/` (crate `arima-api`, edition 2024) is the canonical backend; toolchain pinned by `rust-toolchain.toml` (1.100.1, rustfmt + clippy).
- One module per domain under `rust-api/src/` (large ones split into per-flow submodule dirs, e.g. `procurement/`, `fulfillment/`); `main.rs` = composition root. Outbox worker = `rust-api/src/bin/outbox-worker.rs`.
- `web/` (vanilla HTML/CSS/JS) embedded via `include_str!` in `main.rs`, served at `/app/` — **rebuild Rust after edits** (a test asserts asset linkage).
- `app/` (Python/FastAPI) = compatibility/parity reference until cutover gates pass. Root `Dockerfile` stays Python for production on Railway (`ARIMA Ops / production`).
- `integrations/php-client/` = separate PHP 8.5 Composer package (HTTP client only); tested by path-filtered `php-integration.yml` via `composer update` (no committed lockfile) + `composer install` + `composer test` inside that directory.
- **Modular monolith only** — no services, broker, K8s production hosting, frontend tree, or single-crate→workspace/module-crate split without accepted ADR. ADR-009/010 Accepted for v0.1.0; ADR-011 (K8s staging) uses inert placeholders; ADR-012/013 defer crate/schema splits (re-review ≤ 2027-06-30); ADR-014 covers image/release/staging hardening; ADR-015 defers a production inbound receiver (fixture only).
- **PostgreSQL authoritative**. `migrations/` (Alembic) = single schema lineage (head `0028_ai_provenance`). Never rename/reorder/edit applied revisions. `supabase/migrations/` = separate Supabase CLI lineage for auth/RLS — do not confuse or reapply hosted migrations.
- `api/openapi.yaml` = OpenAPI contract. Every `.route(...)` needs matching method+path+operation. Coverage script `scripts/qualification/check-openapi-coverage.sh` (needs python3) parses `.route(...)` calls textually in `rust-api/src` and fails on any undocumented method+path — it never starts the server and is **method+path only**. `scripts/qualification/validate-openapi.py` (`tests/test_openapi_contract.py`, wired into core qualification) validates OpenAPI 3.1.0 structure, local `$ref`s, unique operationIds, path parameters, response descriptions/status tags and shared error components; neither script proves handler request/response shape parity.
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
python3 scripts/qualification/validate-openapi.py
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
  - Outbox integration (`rust-api/tests/outbox_worker.rs`): `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL` — **skips with a print, does not fail**, when unset (unless `ARIMA_REQUIRE_OUTBOX_TEST=1`, as set in core qualification, which panics/fails instead); green `cargo test` without them ≠ outbox covered
  - `GET /health/live` and `/health/startup` = no DB; `GET /health/ready` = bounded `SELECT 1`; health includes `version` + non-secret `revision`. `/metrics` is internal Prometheus text only and never calls worker-only outbox functions.
- Python `pytest` **skips** (not fails) DB integration tests when `DATABASE_URL`/`RUST_DATABASE_URL` unset (`tests/conftest.py`) — a bare green run proves only unit tests. Core qualification sets `ARIMA_REQUIRE_DB_TESTS=1` (conftest fails instead of skipping) and asserts required node IDs actually ran via `scripts/qualification/verify-pytest-results.py` on JUnit XML.
- Passing Rust health/auth slice test ≠ full backend parity. Parity = Python suite + CI PG-backed readiness + Dev Container Compose smoke.
- Qualification entrypoints: `scripts/qualification/` (wired by `.github/workflows/`). CI applies full Alembic up/down/up, verifies head `0028_ai_provenance`, runs `rls-audit.sql`, dead-letter requeue and idempotency retention qualification, validates OpenAPI, and checks container UID/labels/read-only runtime. Recovery smoke compares restored vs source revision dynamically.

## Git & CI Discipline

- `main` ruleset (`gh api repos/…/arima/rulesets`): PR required, **0 approvals**, required checks = `Rust compile and release build` + `Rust and PostgreSQL qualification`, `bypass_actors: []`, **`enforcement: active`** (re-enabled 2026-12-15; had been found `disabled` on 2026-12-14 — verify current enforcement via the API before assuming PRs are gated). Break-glass: disable ruleset via API/UI (audit-logged), make the change, restore enforcement.
- Core qualification triggers on PRs to `main`/`arima`, pushes to `main`/`arima`, merge groups. `security-scans.yml` is path-filtered to lockfile/Dockerfile/policy/workflow changes. Green run on stale head proves nothing for new head — check the exact PR SHA and confirm critical DB-backed tests were not skipped.
- `kubernetes-staging-manifest-validation.yml` runs only the staging-preflight tests with `pytest --noconftest` (PyYAML only, no FastAPI app import) — don't remove `--noconftest` or add app imports to `tests/test_staging_deploy_preflight.py`.
- CI reads pinned versions from tracked manifests instead of inline copies: `rust-toolchain.toml` via `scripts/ci/install-rust-toolchain.sh`, `.python-version` via `actions/setup-python`, and Cargo/OpenAPI version parity via `scripts/ci/verify-release-metadata.sh`. Do not re-hardcode versions in workflows.
- **Sign commits (GPG)**. Use GitHub `…@users.noreply.github.com` for author/committer email — private primary email → GH007 push rejection; signing key UID email ≠ commit email → Unverified (`bad_email`).
- Work in clean worktree/branch off `origin/main`; stage explicit paths only; check `git diff --cached --stat` — never sweep unrelated changes.
- Workflow hygiene (all `.github/workflows/*`): explicit least-privilege `permissions` (`contents: read` everywhere except `release.yml`; k8s manifest check adds `packages: read`), third-party actions SHA-pinned, no `pull_request_target`, only `secrets.GITHUB_TOKEN` (no custom/org secrets), no `${{ }}` inside `run:` (hoist interpolations into `env:`). Keep it that way.
- `release.yml` is the by-design exception: tag/dispatch-triggered, `contents: write` + `packages: write` for GHCR login; publishes version tags only (no `:latest`, `make_latest: false`), emits `release-manifest.json` with both digests/Alembic head/validation evidence, and requests Buildx SBOM + `provenance: mode=max`. Both Rust images use numeric UID `10001:10001`, OCI labels, and CI read-only/dropped-capability checks; `security-scans.yml` runs pinned `cargo-audit` and Trivy with HIGH/CRITICAL failing and `.github/security-exceptions.md` as the documented exception policy. The one current `cargo-audit` ignore is `RUSTSEC-2026-0459` (`libsqlite3-sys` via the unreachable optional sqlx-sqlite dep in this postgres-only build) with a dated record in `.github/security-exceptions.md` — don't widen ignores silently.
- Never embed real private keys/tokens in tests/fixtures or workflows; generate ephemeral credentials in-workflow. (`#[cfg(test)] TEST_OIDC_PRIVATE_KEY` in `auth.rs` is a known test-only signing fixture, not a real credential — don't "fix" it and don't copy the pattern for real secrets.)
- No repo-pinned local workflow linter (`actionlint`/`shellcheck`/`yamllint` are not in the tree) — validate edits with `python3 -c "import yaml; yaml.safe_load(open(f))"` and let CI judge the rest. This dev box is **aarch64**: fetch `*_linux_arm64` release assets (x86-64 binaries die here with `Illegal instruction`).

## PR & Branch Inspection (this box)

- `gh` is authenticated here (`nyeinpyaesone-ui`, `repo`/`workflow` scopes), but `api.github.com` HTTPS is flaky on this box: `gh`/plain `curl` can fail with `TLS handshake timeout` while `curl -4 https://api.github.com/zen` succeeds (no IPv6 route). Retry before calling the API down, and never read an API failure as "PR missing" — git is the source of truth for refs.
- A `refs/pull/<N>/head` ref exists for closed and merged PRs too: refs prove the number exists, not that the PR is open. Use `gh pr list --state all --limit 200` for state.
- Git over SSH as `root` fails host-key verification (`/root/.ssh/known_hosts` is absent). Use the explicit key: `GIT_SSH_COMMAND='ssh -i /home/devuser/.ssh/id_ed25519 -o IdentitiesOnly=yes -o UserKnownHostsFile=/home/devuser/.ssh/known_hosts'`. Repo-scoped alternative key: `/home/devuser/.ssh/arima`.
- Local/tracking branches: `git branch -vv`; remote branches: `git branch -r` (`origin/*`).
- PR heads: `GIT_SSH_COMMAND='…' git ls-remote --refs origin 'refs/pull/*/head' | sort -k2 -V`. Refs also exist for closed/merged PRs.
- Never check out a PR into a dirty tree. Fetch + isolated worktree: `git fetch origin pull/<PR>/head:pr-<PR> && git worktree add --detach /tmp/opencode/arima-pr-<PR> pr-<PR>`. Bulk: `git fetch origin '+refs/pull/*/head:refs/remotes/origin/pr/*'` then `git worktree add --detach /tmp/opencode/arima-prs/pr-<N> refs/remotes/origin/pr/<N>`; remove with `git worktree remove <path>` (or `rm -rf` the dir + `git worktree prune`).
- Old PR branches drift: `git diff origin/main...pr-<PR>` shows stale-base noise. Check `git rev-list --count origin/main..pr-<PR>` first; `0` means the PR has no unique commits left.

## Constraints (Non-Negotiable)

- Financial/inventory writes: tenant-scoped, permission-checked, idempotent, audited **in same transaction**; posted journals, stock movements, audit records **immutable**.
- Tenant context: transaction-local via `set_config('app.tenant_id', ...)` — no session-persistent tenant state with pooled connections.
- Outbox delivery: at-least-once; destination dedupes on `Idempotency-Key` / `X-Arima-Event-Id`. Webhook credentials in secret manager (`ARIMA_OUTBOX_WEBHOOK_SECRET` ≥32 chars), never in `.devcontainer/.env`.
- Outbox worker: independent Rust process; reads via `arima_outbox_*` DB functions; signs short-lived HS256 JWT in `X-Arima-Delivery-Token`; max 8 concurrent deliveries; lease (default 60s, min 30s) > 10s HTTP timeout.
- Money/quantities: exact decimal (`NUMERIC`) end-to-end — **never float** for ledger/stock.
- SHA-256 hex digests: zero-padded 64-char lowercase hex (`{:02x}` per byte) — encoding changes silently break idempotency replay and signed payload claims.

## Known gaps vs the engineering plan (verified 2026-12-16)

Facts that *look* present but aren't — re-verify before relying on them; `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` owns the broader gap register. Trust code/CI over old checkpoints or retired `MASTER-`/`REMAINING-IMPLEMENTATION-PLAN.md` snapshots.

- AI runs/proposals persist server-assigned immutable provenance `ai_generated` (migration `0028_ai_provenance`) and reject model-supplied provenance, but the API still uses the shared runtime DB pool; a separate read-only AI role/pool or narrow ledger routines is a **dated deferral** in `docs/integration/AI-AGENT.md`. The runtime role still has legitimate finance/inventory write access, so an AI DB-role split must not be done by blanket revoke.
- `idempotency_keys` has operator-only bounded tenant-scoped pruning (`arima_prune_idempotency_keys`, ≥30 days, batch 1–1000, excludes AI-linked rows; runtime DELETE/EXECUTE revoked). The `integrations.outbox.reconcile` permission from migration `0020` remains unused by any API route; removing it requires a separate approved forward migration.
- Dead-letter creation and the tested operator requeue script (`scripts/operations/requeue-outbox-dead-letter.sh`, single-row tenant-scoped + same-transaction audit, runtime UPDATE/DELETE revoked) exist; there is still no fully automated worker replay/reconciliation workflow or staging receiver qualification.
- Inbound webhook receiver is contract + deterministic fixture/tests only (ADR-015); no production receiver deployable exists. Staging still requires an approved external receiver and NetworkPolicy.
- `/metrics` is internal aggregate Prometheus text (health/version, request counts/latency/errors, DB pool/readiness); it is not a full production telemetry stack — no distributed traces, alerting or load baselines yet. Worker `arima_outbox_metrics()` remains worker-only (runtime `EXECUTE` denied).
- Container/release/staging artifacts (OCI labels, UID 10001, read-only CI smoke, pinned Trivy/cargo-audit workflow, digest release manifest, SBOM/provenance, zero-digest rejection preflight) are committed (first CI runs on the gap-closure branch exposed and fixed scan/staging job failures — the `RUSTSEC-2026-0459` exception and the staging `--noconftest` fix — but re-verification must always be checked on the exact head in CI); local box has the Docker CLI but no running daemon and no `kubectl`. Checked-in `k8s/staging` remains intentionally non-deployable until real digests + approved NetworkPolicy.
- RLS catalog audit (`docs/architecture/rls-audit.md`) covers the local Alembic head and role ACL assertions; staging/production Supabase `auth` and full ERP invariant/concurrency suites remain separate qualification work.

## Key References

- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — target blueprint, boundaries, cutover gates
- `docs/architecture/repository-structure.md` — repo structure, module boundaries
- `docs/architecture/transaction-boundaries.md` — Atomic/outbox/eventual transaction rules
- `docs/architecture/module-pattern-audit.md` — flat-module pattern audit (ADR-012)
- `docs/architecture/rls-audit.md` — catalog RLS/runtime-role audit (ADR-013)
- `docs/architecture/adr/` — accepted ADRs (ADR-012..015 latest decisions)
- `docs/integration/API-CONTRACT.md` — Python-vs-Rust parity contract
- `docs/integration/AI-AGENT.md` — AI provenance, allowlist and dated DB-role deferral
- `docs/integration/webhook-receiver-contract.md` — inbound receiver contract/fixture (ADR-015)
- `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` — maintained v0.1.0 checklist; historical PR #11/#41 checkpoints are superseded — verify against repo/CI
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/operations/pre-deployment-runbook.md` — merge order, hosted schema rollout, release and staging gates
- `docs/operations/idempotency-retention.md` — operator pruning window/runbook
- `docs/operations/outbox-worker.md` — worker contract, metrics grant list, replay runbook
- `docs/operations/KUBERNETES-STAGING-PLAN.md` — staging prerequisites/preflight
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/CODING-STANDARDS.md` — coding standards
- `docs/development/DEVELOPER-GUIDE.md` — developer guide

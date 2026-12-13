# AGENTS.md

Repository-wide instructions for every coding, research, review and release agent working in ARIMA. Read this file before acting. The detailed project lifecycle, all 23 engineering areas, code-review procedure and MVP v0.1.0 release gates are defined in [the Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md).

## 1. Authority and project goal

- Repository: `nyeinpyaesone-ui/arima`; release target: MVP `v0.1.0`; integration branch: `main`.
- Follow the source-of-truth order in the Engineering Playbook. Accepted ADRs govern architecture decisions; the implementation roadmap governs business-slice sequence; this file governs mandatory agent behavior.
- Verify the actual code, migrations, tests, workflow runs and deployment configuration. A README, roadmap, issue, PR description or agent assertion is not proof of implementation.
- Rust/Axum/Tokio is the target backend and `rust-api/` is the canonical Rust crate. `app/` remains the Python/FastAPI compatibility and behavioral-parity reference until all Rust cutover gates pass.
- PostgreSQL is authoritative for business and financial state. Alembic under `migrations/` is the only schema migration lineage during the transition; SQLx is the Rust data-access layer, not a competing migration system.
- The current `web/` directory is a dependency-free preview using demo fixtures; do not claim a production React frontend exists unless a real frontend source tree and authenticated workflows are verified.
- Keep a modular monolith. No microservices, broker, Kubernetes, Redis dependency, frontend framework, paid hosting or new production resource without a demonstrated need, accepted ADR and explicit authorization.

## 2. Mandatory task workflow

1. Read this file, [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md), relevant ADRs, the applicable roadmap slice, coding standards and environment/API contracts.
2. Inspect current branch, `git status --short`, `git diff`, `git diff --cached`, exact base/head SHAs, relevant PR history and existing tests.
3. Read the full changed files and relevant callers, SQL, migrations, route registration, configuration and tests. Inspect untracked files.
4. Search for existing patterns and verify uncertain library/API behavior against pinned dependencies and authoritative docs.
5. Propose the smallest scoped implementation; identify affected data, API, tenant/security, operational and rollback boundaries.
6. Implement the behavior and its tests together. Keep HTTP handlers thin; enforce invariants in domain/application/database layers.
7. Run relevant commands and capture exact command, environment, SHA and outcome. Do not claim unrun commands.
8. Review the complete diff for correctness, secrets, generated files, accidental scope and docs consistency.
9. Commit to the existing task branch/PR when one exists. Do not create duplicate branches or PRs for the same work.
10. Verify all required CI checks against the final exact commit SHA. Re-run after every code change.

If required context, permission, tool access, runner evidence or acceptance criteria are missing, report the blocker. Do not guess, bypass gates or claim success.

## 3. Repository map and architecture boundaries

- `rust-api/`: canonical Rust 2024/Axum/Tokio API crate; toolchain pinned by root `rust-toolchain.toml` (1.100.1); lockfile at `rust-api/Cargo.lock`.
- `app/`: retained Python/FastAPI compatibility and parity reference.
- `migrations/`: authoritative Alembic migration history. Never rewrite, rename or reorder a revision applied to a shared environment; add a forward correction.
- `api/openapi.yaml`: API contract; currently declares OpenAPI 3.1.0. Do not upgrade its version without validating the entire parser/generator/client toolchain. Every registered HTTP method must have a matching path and operation; `scripts/qualification/check-openapi-coverage.sh` checks Rust route-to-OpenAPI method coverage, including `/api/v1` router mounting (requires `python3`), but does not prove request/response schema or runtime behavior parity.
- `supabase/`: project config, source-controlled SQL and local/disposable qualification; remote project operations are separate and require authorization.
- `scripts/`, `scripts/qualification/`, `.github/workflows/`: local setup, reusable qualification and CI.
- `.devcontainer/`: isolated local development topology.
- `web/`: dependency-free browser preview, not a separate frontend build.
- `docs/architecture/adr/`: accepted decisions; supersede decisions through a new ADR rather than silently rewriting history.
- `docs/development/`, `docs/integration/`, `docs/operations/`: developer rules, contracts and operational procedures.

The current crate intentionally keeps Rust modules under `rust-api/src/*.rs`. Do not create empty target directories or reorganize modules solely to match a conceptual diagram. Preserve route contracts and imports when refactoring.

Business routers are declared without the `/api/v1` prefix and nested under `/api/v1` in `main.rs`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are top-level. The preview is registered at `/app/`; OpenAPI documents `/app`.

## 4. Local environment and commands

Requires a Docker-compatible `docker` CLI and Compose v2 (Docker Engine or compatible Podman setup).

- Host credential bootstrap: `bash scripts/dev-env-setup.sh --generate-env-only`
- In Dev Container: `bash scripts/dev-env-setup.sh --in-container`
- Host full bootstrap: `bash scripts/dev-env-setup.sh`
- Compose helper: `bash scripts/arima-rust.sh <setup|build|check|run|start|up|logs|down>`
- Local direct API port: 8000; Nginx: 8080; preview: `http://localhost:8080/app/`.
- Keep `.devcontainer/.env` paired with its `arima-postgres-data` volume. If the volume remains but credentials are missing, restore the matching credentials; do not generate replacements or delete the volume.
- Outbox worker is opt-in via Compose profile `outbox`; it requires `ARIMA_OUTBOX_WEBHOOK_URL` and `ARIMA_OUTBOX_WEBHOOK_SECRET` (minimum 32 characters). Keep the secret in an approved secret manager, never Git or `.devcontainer/.env`.

Run from repository root; Cargo dependency-sensitive commands must use `--locked`:

```bash
cargo metadata --manifest-path rust-api/Cargo.toml --locked --no-deps --format-version 1
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
bash scripts/qualification/check-openapi-coverage.sh
.venv/bin/ruff check app migrations tests
.venv/bin/pytest
```

Database-backed tests require reachable isolated PostgreSQL. Handler tests use `RUST_DATABASE_URL`; DB-backed unit tests use `ARIMA_DB_ADMIN_URL`; outbox integration tests also require `ARIMA_OUTBOX_DATABASE_URL`. Python DB tests may skip if no DB URL is configured. A skipped test is not a pass. Never point local/CI qualification at production.

## 5. Environment and secret rules

- Rust API: `RUST_DATABASE_URL` (or legacy `DATABASE_URL`); Alembic: `MIGRATION_DATABASE_URL`; outbox worker: `ARIMA_OUTBOX_DATABASE_URL`.
- OIDC issuer is configured through `SUPABASE_URL` or `ARIMA_OIDC_ISSUER`; audience defaults to `authenticated`; tenant claim defaults to `tenant_id`. Protected requests must fail closed without valid issuer/audience/JWKS and trusted tenant mapping.
- Separate local admin, migration-owner, runtime and worker database identities. The API never receives admin or migration-owner credentials.
- Never commit secrets, tokens, local env files, production dumps or customer data. Never place credentials in PR/issue/Notion content, logs, browser bundles or image build arguments.
- Do not create or mutate hosted resources, secrets, environments, database schemas, Auth hooks or deployments without explicit authorization. Check free-tier/plan eligibility before proposing resource creation.

## 6. Non-negotiable data and security invariants

- Runtime and worker roles are non-superuser, `NOBYPASSRLS`, and do not own protected business tables. Verify these properties in PostgreSQL tests using the actual runtime identity.
- Enforce tenant isolation in application authorization and PostgreSQL RLS. Missing tenant context denies access. Set tenant context transaction-locally (for example `set_config('app.tenant_id', ..., true)`); never store it in pooled session state.
- Never trust client-supplied tenant ID, role, permission, approval status, payment settlement status, stock availability or journal totals.
- Sensitive business/financial writes are tenant-scoped, permission-checked and atomic. Audit and idempotency records commit in the same transaction. Posted journals, settlements, stock movements and audit history are immutable; corrections use explicit reversals/adjustments.
- Use exact decimal/NUMERIC arithmetic for money and quantities; define currency, UOM and rounding policies. Never use floating point for ledger or stock values.
- Never hold a DB transaction across a network call. Outbox delivery is at-least-once; receivers deduplicate using stable event ID/idempotency key.
- AI/model/plugin output is untrusted. AI may read only authorized, tenant-scoped data and propose work; it cannot approve itself or autonomously post journals, settle payments, move stock or bypass existing domain workflows.

## 7. Testing, CI and code review

- A unit test or route-presence check does not prove database, tenant, concurrency, API or end-to-end correctness. Follow the layered test strategy in the playbook.
- Verify migration upgrade/downgrade/re-upgrade against disposable PostgreSQL; test RLS-negative and concurrency cases with a non-owner runtime role.
- Every required CI workflow must finish on the exact proposed PR head SHA. Queued, skipped, cancelled, startup-failed, zero-job, stale-head and timed-out checks are not passing.
- Keep PR validation read-only and use least-privilege workflow permissions. Pin third-party actions to verified full commit SHAs or an approved immutable lockfile mechanism. Never expose secrets to untrusted PR code.
- Apply the mandatory review procedure in the Engineering Playbook: determine scope from working tree/commit/branch/PR, inspect full changed files and context, flag only verified introduced defects, state realistic trigger conditions and impact, use severity accurately, and provide actionable fixes. No flattery or style-only nitpicks.
- Every PR states scope, changed behavior, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback/forward-recovery plan and remaining gaps.
- Never approve or merge based only on a green badge, source presence, an old SHA, a draft PR or skipped checks. Independent security/domain/accounting review is required where the release gate calls for it.

## 8. Git, PR and project-management discipline

- Treat each open PR as a candidate contribution, not a merge queue. Inspect exact base/head SHAs, ancestry, complete diff, unique commits, migration/API impact, review threads and exact-head checks before deciding integrate, rebase, cherry-pick or retire.
- Prefer the existing PR when coherent. Use `git cherry-pick -x` only for reviewed self-contained commits. Rebase only when permitted by branch ownership. Never blindly merge/cherry-pick, force-push shared branches, or duplicate work.
- Preserve useful commits before retiring a branch. Never delete a branch solely because its PR is old.
- GitHub is the implementation/review evidence; Linear is prioritized execution ownership/dependencies; Notion is durable decisions and synthesized status. Keep one source of truth for each kind of record; do not copy secrets.
- Status vocabulary is controlled: `PLANNED`, `IMPLEMENTED`, `TESTED`, `INDEPENDENTLY_REVIEWED`, `STAGING_QUALIFIED`, `RELEASE_APPROVED`, `PRODUCTION_DEPLOYED`, `BLOCKED`. Never infer a later state from an earlier one.

## 9. Release and production boundary

- MVP release gates are conjunctive: platform/CI; database/security; procurement/inventory; sales/fulfillment; POS/finance; integration/recovery; staging/release evidence; explicit cutover approval.
- Release artifacts must identify source SHA, immutable image digest, schema revision, lockfiles, test evidence, SBOM/provenance, review approvals and rollback/forward-recovery plan.
- Promote the exact artifact digest that passed staging. Do not rebuild a different image for production.
- Keep the current Python production runtime until Rust parity, independent security/domain/accounting review, staging, backup/restore, rollback and explicit production approval are evidenced.
- No remote migration, production secret/config change, service creation, deployment or runtime cutover without explicit user authorization.

## 10. Required reporting

At completion, report only what the tools and tests verified:

1. Files/commits/PR changed, with exact branch and SHA.
2. Commands and checks that actually passed.
3. Failures, skipped checks, unavailable tools and unverified claims.
4. Remaining blockers, owner/dependency and next safe action.
5. Whether the result is merely implemented, tested, independently reviewed, staging-qualified or release-approved.

Do not claim MVP completion, merge readiness, security compliance, successful deployment or production readiness without the corresponding evidence and approvals.

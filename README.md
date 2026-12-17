# ARIMA Operations Platform

Independent implementation of the ARIMA Enterprise Operations Platform.

Repository documentation index: [docs/README.md](docs/README.md).

## Architecture decision

**Rust is the canonical backend language and final runtime target.** The accepted decision is recorded in [ADR-008](docs/architecture/adr/ADR-008-rust-backend-migration.md), which supersedes the earlier Python/FastAPI target-language decision.

Target backend stack:

- Stable Rust with Axum and Tokio.
- SQLx for asynchronous PostgreSQL access.
- Serde for serialization and tracing for structured observability.
- Modular monolith; do not introduce microservices without measured need.
- PostgreSQL remains the authoritative source of business and financial truth.
- A dependency-free browser preview lives in `web/` and is served by the Rust API at `/app/`. It uses demo fixtures until versioned read APIs and authenticated browser sessions are qualified.

## Migration status

The Rust backend includes service metadata, liveness/readiness, OIDC-backed identity, and initial ERP workflows for procurement/goods receiving, inventory movements and reservations, sales orders/fulfillment/returns, invoice and cash settlement posting, treasury reconciliation, finance reporting, POS checkout/session close, and the PostgreSQL outbox worker. These are implementation slices, not a declaration of complete domain parity or production qualification. POS non-cash provider settlement/recovery, accounting policy edges, branch/UOM enforcement in core transactions, and end-to-end cross-domain qualification remain gaps. The existing Python/FastAPI implementation remains temporarily in the repository as a compatibility and behavioral-parity reference. Alembic remains the authoritative migration runner during the port.

**The migration is not complete.** Do not remove the Python implementation, change the production Docker entrypoint, or cut over the live Railway production service until Rust parity is demonstrated for:

- OIDC/JWKS authentication, tenant identity, RBAC, and forced PostgreSQL RLS.
- Transaction boundaries, tenant context, append-only audit events, and idempotency.
- Double-entry accounting and inventory movement/reservation invariants.
- Existing API contracts, error behavior, readiness, observability, and recovery.
- PostgreSQL integration tests under the dedicated non-owner `NOBYPASSRLS` runtime role.

Python references in the current repository are migration-only unless a specific operational dependency is documented. The previous Python-first decision is historical and superseded; Git history is retained.

## Database and security guardrails

- PostgreSQL owns business and financial state.
- Keep the existing Alembic migration lineage and database-enforced constraints/RLS authoritative during the port. Do not create a competing schema history.
- Separate the API runtime role from the migration-owner role. The runtime role must be non-superuser, `NOBYPASSRLS`, and must not own protected tables.
- Tenant context must be transaction-scoped and safely reset across pooled connections.
- Financial and inventory writes must be tenant-scoped, permission-checked, idempotent, and audited in the same transaction.
- Posted journals, stock movements, and audit records must remain immutable.
- Redis, if introduced, is for cache/coordination—not financial truth.
- The bounded AI planner is an optional Rust API capability; its configured LLM provider is not an ERP source of truth and cannot execute business writes.
- AI integrations must not bypass business policy or authoritative commits.
- Runtime configuration is fail-closed and environment-driven: the API requires `RUST_DATABASE_URL`/`DATABASE_URL` (pool capped at 10 connections, 5s acquire timeout) and binds `PORT` (default `10000`); OIDC verification reads `SUPABASE_URL`/`SUPABASE_JWKS_URL`, `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, and `ARIMA_OIDC_TENANT_CLAIM`. The outbox worker has a separate configuration and secret contract, including `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL`, and `ARIMA_OUTBOX_WEBHOOK_SECRET`; see the [general environment and secret contract](docs/operations/environment-variables.md) and [outbox worker configuration](docs/operations/outbox-worker.md).
- No production credentials or secrets belong in Git.

## ERP domain scope and architecture

The long-term ERP domain model covers Finance & Accounting, HCM, SCM, Manufacturing/MRP, and CRM as bounded contexts in one Rust modular monolith. For v0.1.0, delivery prioritizes procurement/receiving, inventory controls, sales/fulfillment/returns, POS/payment/closing, and core finance reconciliation. HCM/payroll, manufacturing/MRP, full CRM, advanced forecasting and broad AI automation are deferred beyond v0.1.0 unless a separately approved requirement changes the scope.

- [Target architecture blueprint, boundaries and cutover gates](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure and module boundaries](docs/architecture/repository-structure.md)
- [ADR-009: ERP bounded contexts](docs/architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010: API contracts, webhooks and MCP](docs/architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [Functional and non-functional requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md)
- [Implementation roadmap and acceptance gates](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)
- [Coding standards](docs/development/CODING-STANDARDS.md)
- [Developer guide](docs/development/DEVELOPER-GUIDE.md)

## Repository layout

```text
rust-api/         Canonical Rust backend (crate arima-api): Axum/Tokio/SQLx modular monolith,
                  one module per domain, plus the outbox-worker binary (src/bin/)
app/              Python/FastAPI compatibility & behavioral-parity reference (until cutover)
api/              OpenAPI contract (openapi.yaml); every route must have a matching entry
web/              Dependency-free browser preview embedded in the Rust binary, served at /app/
migrations/       Alembic schema lineage (authoritative; never rewrite applied revisions)
supabase/         Supabase CLI config, separate auth/RLS migration lineage, and tests
integrations/     Client integrations (e.g. php-client)
k8s/              Kubernetes staging manifests (inert placeholders per ADR-011)
scripts/          dev-env-setup.sh, arima-rust.sh, db helpers, and qualification checks
tests/            Python parity test suite
docs/             Architecture, ADRs, development, integration, operations, runbooks
Dockerfile        Production image (Python runtime until Rust cutover gates pass)
Dockerfile.outbox-worker  Image for the PostgreSQL outbox worker
```

## Codebase at a glance

Verified repository metrics (December 2026):

| Area | Measured content |
| --- | --- |
| Rust backend (`rust-api/`) | ~16,100 lines across 25 Rust modules declared by the composition root, plus the `outbox-worker` binary; crate edition 2024 on Axum 0.8, Tokio, SQLx 0.9 (rustls), jsonwebtoken 12 |
| Python parity reference (`app/`) | ~2,500 lines: FastAPI surface (`main.py`, `auth.py`, `finance.py`, `inventory.py`) with SQLAlchemy models in `models.py` |
| API contract (`api/openapi.yaml`) | 128 operations over 90 documented paths — 84 under `/api/v1` plus the `/`, `/app*` and `/health/*` service routes — spanning accounting, CRM, finance, fulfillment, inventory, manufacturing, organization, people, POS, procurement, sales, treasury, and AI agent runs |
| Schema (`migrations/versions/`) | 27 Alembic revisions creating 32 tables (tenants/users/RBAC/audit/idempotency core plus accounting, inventory, procurement, POS-adjacent, supplier advances, and `ai_agent_runs` / `integration_outbox`) |
| Supabase lineage (`supabase/migrations/`) | 4 separate auth/RLS hardening migrations with SQL test coverage |
| Browser preview (`web/`) | ~1,440 lines of dependency-free HTML/JS embedded into the Rust binary via `include_str!` and served at `/app/` |
| CI (`.github/workflows/`) | 7 workflows: Rust core qualification, Kubernetes staging manifest validation, PHP integration, release, and three Supabase qualification suites |
| Tests | 8 Python parity test modules (`tests/`, plus `conftest.py`), Rust unit/integration tests including `tests/outbox_worker.rs`, and shell-based qualification harnesses in `scripts/qualification/` |

The Rust router (`rust-api/src/main.rs`) composes 20 route modules under `/api/v1`; shared support modules (such as authentication, domain policy, contracts, and AI provider integration) remain in the same crate. Each route module owns its handlers and OpenAPI-mapped paths, keeping the modular-monolith boundary mechanical rather than conventional.

## Common commands

Run from the repository root (always use `--locked` for Cargo):

```bash
# Rust checks and builds
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

# Python parity suite
pytest

# Qualification (requires a local database and environment)
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh
```

## Development bootstrap

From the repository root, prepare local-only credentials:

```bash
bash scripts/dev-env-setup.sh --generate-env-only
```

Then open/reopen the repository in the Dev Container. Its configured `postCreateCommand` runs:

```bash
bash scripts/dev-env-setup.sh --in-container
```

For a host-based Docker/Podman Compose workflow, run `bash scripts/dev-env-setup.sh` from the repository root. The setup stores ignored local credentials in `.devcontainer/.env`, preserves an existing credential file/database volume, and uses the PostgreSQL 17 Compose service. It provisions separate administrator, runtime, migrator and outbox-worker roles; applies the existing Alembic migration lineage and least-privilege grants; then runs Python parity and Rust qualification. The outbox worker is an optional Compose profile and is not started by the default workspace.

For environment configuration, see [environment and secret contract](docs/operations/environment-variables.md).

## Browser preview

Start the Rust API against a qualified local PostgreSQL database, then open `http://localhost:10000/app/`. The static preview is served by Axum on the same origin, so its readiness probe does not require permissive CORS. Dashboard figures are illustrative fixtures; no ERP writes are enabled. See [browser preview guide](web/README.md).

## API integration

The API prefix is `/api/v1`. The existing Python accounting and inventory routes are the parity contract; the Rust implementation has not completed production qualification. See [API integration contract](docs/integration/API-CONTRACT.md) for exact paths, headers, error semantics, and frontend wiring guidance.

Supabase OIDC is the intended external identity integration, but the approved deployment project/issuer configuration must be confirmed before remote changes. The Rust API derives the issuer from `SUPABASE_URL` (or accepts the exact `ARIMA_OIDC_ISSUER` override), verifies asymmetric JWT signatures from the configured JWKS endpoint, and expects audience `authenticated`. For tenant resolution, set `ARIMA_OIDC_TENANT_CLAIM=tenant_id`. The source-controlled custom access-token hook validates trusted `app_metadata.active_tenant_id` against active membership and emits a top-level `tenant_id` claim. **The local Supabase hook is disabled** until the trusted tenant-membership provisioning/synchronization workflow and reconciliation checks exist. The API can start without OIDC configured, but protected requests fail closed. CI validates SQL against disposable PostgreSQL fixtures; it does not activate the remote hook or provision Supabase users/tenant assignments.

## Validation

The bootstrap runs both Rust checks and the Python parity suite. CI separately exercises PostgreSQL-backed readiness, the Dev Container Compose smoke test, workflow linting, and non-root runtime validation of the root Python, Rust API and outbox worker images. A successful Rust health/auth slice test alone is not evidence of full backend parity.

## Deployment and cutover

- [ADR-011: Kubernetes staging platform](docs/architecture/adr/ADR-011-kubernetes-staging-platform.md)
- [Kubernetes staging deployment plan and qualification gates](docs/operations/KUBERNETES-STAGING-PLAN.md)

Kubernetes is the approved authoritative staging platform only. Staging delivery is automated in two gated GitHub Actions stages: a green `main` build publishes `sha-<commit>` API and worker images with digests, SBOM and provenance; a manual dispatch of the Kubernetes workflow, bound to the `staging` environment, deploys those immutable digests and waits for rollout. The root `Dockerfile` and the live Railway production service (`ARIMA Ops / production`) remain on the existing Python runtime until Rust parity, security, staging, and recovery gates pass, and are not wired to this workflow. A Render web service (`arima-platform-api-5tmh`) was observed active on 2026-12-14 and serving the Python runtime; its current status and ownership are unverified. Reconcile its intended staging/legacy role before changing or decommissioning it. Do not redeploy or modify that service as part of the Rust cutover.

## Documentation map

`docs/` holds 28 markdown documents organized by concern; [docs/README.md](docs/README.md) is the index.

- `docs/architecture/` — target architecture blueprint, Rust runtime design, repository structure, and ADRs (ADR-008 Rust migration, ADR-009 ERP domains, ADR-010 API contracts, ADR-011 Kubernetes staging).
- `docs/development/` — coding standards, developer guide, engineering playbook.
- `docs/integration/` — OpenAPI/API contract, ERP domain requirements, AI agent integration, Supabase tenant claim hook.
- `docs/operations/` — master/remaining implementation plans, ERP roadmap, Kubernetes staging plan, outbox worker runbook, environment variables, secure deployment onboarding, finance implementation handoff, business modules.
- `docs/runbooks/` — operational procedures (e.g. Supabase RLS auto-enable remediation).

## Analysis notes (current state)

- **Parity and route surface:** the OpenAPI contract lists 128 operations. The Python reference exposes health, root, `/api/v1/me`, and mounted accounting and inventory routers (including journal and stock-receipt workflows); it is not limited to health and identity endpoints. Rust implements a substantial route surface, but contract-only operations remain—for example, `GET /api/v1/accounts` is present in OpenAPI without a matching Rust route. `scripts/qualification/check-openapi-coverage.sh` checks registered Rust routes against OpenAPI; it does not prove the reverse (that every contract operation has an implementation). Track missing contract-to-route coverage separately.
- **Migration hygiene:** two revisions share the `0021` prefix (`0021_supplier_invoice_match_indexes` and `0021_supplier_invoice_reference`) with an explicit `0022_merge_*` revision resolving the branch — do not linearize or rewrite applied history.
- **Security posture:** RLS enforcement is layered across lineages — Alembic revisions add per-domain policies plus a `force_rls` follow-up (`0026_supplier_advances_force_rls`), while the separate Supabase lineage hardens auto-enable/ACL behavior and revokes service-role privileges on the tenant hook. Both lineages have CI suites; keep them in sync when adding tables.
- **Operational risk areas flagged in the docs and code:** POS non-cash provider settlement/recovery, accounting policy edges, branch/UOM enforcement in transactional writes, and end-to-end cross-domain qualification are the primary open gaps before cutover.
- **Extension points:** `integrations/php-client` is a generic PHP HTTP client: callers provide request paths and receive decoded values typed as `mixed`; it does not currently provide generated operation methods or contract models. `k8s/staging` keeps zero-digest placeholders in version control; CI validates the template, and only the explicitly dispatched, `staging`-environment-gated job pins published digests and applies them. No production cluster is authorized by this repository.

Production cutover requires a reviewed Rust production image, verified `/health/ready` behavior and platform `PORT` binding, independent Rust/PostgreSQL/security review, staging qualification, backup/restore evidence, and explicit release approval. No remote migration or live deployment is authorized by ADR-008 alone.

## Next steps

Execution follows the phase gates in [ERP implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md); per-slice acceptance always requires the 10-point checklist (policy, RLS/grants, tested migrations, service-layer rules, OpenAPI contract, authz/audit/idempotency, PostgreSQL + RLS-negative + concurrency tests, exact-head CI evidence, docs, independent review). Immediate priorities:

**Phase 0 — finish platform qualification (blocking)**
- Pass the exact-head Dev Container bootstrap, Compose validation, and Rust/PostgreSQL qualification run; never reuse another head's green run as evidence.
- Verify all required CI jobs start and complete on the same PR head, distinguishing skipped vs. queued vs. failed states.
- Complete the independent security/domain/accounting review of the migration and trigger changes landed from PR #11.

**Phase 1–3 — close remaining ERP workflow gaps**
- Procurement: UOM conversion enforcement, lot/serial/expiry traceability, partial/over-receipt and return concurrency qualification.
- Inventory: auditable operator workflow to repair movement-to-balance drift (reconciliation endpoint is read-only), concurrent-stock tests, and the inventory valuation / account-mapping decision that gates financial postings.
- Sales: pricing/tax policy, pick/pack/delivery lifecycle, credit notes, return disposition, and order-to-cash atomicity tests.

**Phase 4 — POS & finance reconciliation (largest open surface)**
- Signed, replay-protected, idempotent provider webhook processing plus refund/reversal flows; cash/tender variance approval; AP/AR aging and allocation controls; POS-to-bank-to-GL reconciliation with enforced balanced journals, period close, and subledger-to-GL parity.

**Phase 5 — durable integration hardening**
- Exact-head worker/API image builds and ACL/recovery tests; receiver-side deduplication, crash/restart, and multi-worker staging qualification; alert thresholds, dead-letter requeue controls, and incident runbooks.

**Phase 6 — staging & release gates**
- Full request/response schemas for every registered route; end-to-end cross-domain workflow runs; telemetry/load baselines; isolated staging provisioning; rehearsed backup/restore, rollback, and worker recovery; then the separate, explicit production-cutover approval.

**AI coordinator (scoped addition)**
- Add further fixed-schema read-only tools one at a time; connect `PENDING_REVIEW` proposals to existing draft/approval endpoints; stale `PROCESSING`-run recovery; disposable-PostgreSQL negative tests and browser E2E; operator provider/secret configuration.

**Housekeeping**
- Keep the Alembic and Supabase RLS lineages in sync when adding tables; use `scripts/qualification/check-openapi-coverage.sh` to catch registered Rust routes missing from OpenAPI, and separately audit OpenAPI operations for missing Rust handlers; do not linearize the branched `0021_*`/`0022_merge_*` revisions.

Nothing above authorizes remote migrations, live deployment, or removal of the Python reference runtime; those remain gated behind Phase 6 sign-off.

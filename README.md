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

The bootstrap runs both Rust checks and the Python parity suite. CI separately exercises PostgreSQL-backed readiness and the Dev Container Compose smoke test. A successful Rust health/auth slice test alone is not evidence of full backend parity.

## Deployment and cutover

- [ADR-011: Kubernetes staging platform](docs/architecture/adr/ADR-011-kubernetes-staging-platform.md)
- [Kubernetes staging deployment plan and qualification gates](docs/operations/KUBERNETES-STAGING-PLAN.md)

Kubernetes is the approved authoritative staging platform only. The root `Dockerfile` and the live Railway production service (`ARIMA Ops / production`; former Render service decommissioned 2026-12-12) remain on the existing Python runtime until Rust parity, security, staging, and recovery gates pass.

Production cutover requires a reviewed Rust production image, verified `/health/ready` behavior and platform `PORT` binding, independent Rust/PostgreSQL/security review, staging qualification, backup/restore evidence, and explicit release approval. No remote migration or live deployment is authorized by ADR-008 alone.

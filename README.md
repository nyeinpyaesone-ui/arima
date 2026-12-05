# ARIMA Operations Platform

Independent implementation of the ARIMA Enterprise Operations Platform.

## Architecture decision

**Rust is the canonical backend language and final runtime target.** The accepted decision is recorded in [ADR-008](docs/architecture/adr/ADR-008-rust-backend-migration.md), which supersedes the earlier Python/FastAPI target-language decision.

Target backend stack:

- Stable Rust with Axum and Tokio.
- SQLx for asynchronous PostgreSQL access.
- Serde for serialization and tracing for structured observability.
- Modular monolith; do not introduce microservices without measured need.
- PostgreSQL remains the authoritative source of business and financial truth.
- The frontend stack is unchanged; this repository currently has no frontend source tree.

## Migration status

The Rust backend now exposes route sets for accounting, finance reporting/integrity, invoice posting, settlement, inventory, stock operations, procurement, POS, treasury, operations, fulfillment, and ERP extensions, alongside liveness/readiness and OIDC-backed `GET /api/v1/me`. Route presence is not proof of complete domain lifecycle or production parity: the roadmap still marks important AP/AR, cash, procurement, sales fulfillment, HCM, MRP, CRM, and operational workflows incomplete. The existing Python/FastAPI implementation remains temporarily as the compatibility and behavioral-parity reference. Alembic remains the authoritative migration runner during the port.

**The migration is not complete.** Do not remove the Python implementation, change the production Docker entrypoint, or cut over the live Render service until Rust parity is demonstrated for:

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
- AI integrations must not bypass business policy or authoritative commits.
- No production credentials or secrets belong in Git.

## ERP domain scope and architecture

The ERP scope covers Finance & Accounting, HCM, SCM, Manufacturing/MRP, and CRM as bounded contexts in one Rust modular monolith. This is a staged implementation scope, not a claim that every capability is already implemented.

- [Repository structure and module boundaries](docs/architecture/repository-structure.md)
- [ADR-009: ERP bounded contexts](docs/architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010: API contracts, webhooks and MCP](docs/architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [Functional and non-functional requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md)
- [Implementation roadmap and acceptance gates](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)
- [Coding standards](docs/development/CODING-STANDARDS.md)
- [Developer guide](docs/development/DEVELOPER-GUIDE.md)

## Development bootstrap

From the repository root, run:

```bash
./scripts/dev-env-setup.sh
```

For VS Code/GitHub Codespaces, reopen in the Dev Container and run:

```bash
bash scripts/dev-env-setup.sh --in-container
```

The script generates a local-only ignored `.env` with random database passwords, starts the isolated PostgreSQL 18 Compose service, provisions separate administrator/migration/runtime roles, applies the existing Alembic migrations and least-privilege grants, then runs Python parity and Rust checks.

For environment configuration, see [environment and secret contract](docs/operations/environment-variables.md).

## API integration

The API prefix is `/api/v1`. The existing Python accounting and inventory routes are the parity contract; the Rust implementation has not completed production qualification. See [API integration contract](docs/integration/API-CONTRACT.md) for exact paths, headers, error semantics, and frontend wiring guidance.

The selected identity provider is the dedicated Supabase `arima` project. The Rust API derives the issuer from `SUPABASE_URL` (or accepts the exact `ARIMA_OIDC_ISSUER` override), verifies asymmetric JWT signatures from a JWKS endpoint bound to the configured issuer's origin, and expects audience `authenticated`. An explicit `SUPABASE_JWKS_URL` override is rejected if it changes origin or includes URL userinfo, query parameters, or fragments. For tenant resolution, set `ARIMA_OIDC_TENANT_CLAIM=tenant_id`; this claim must be provisioned through a trusted Supabase Auth admin workflow and must match an active tenant plus issuer/subject identity mapping in the ARIMA application database. The API can start without OIDC configured, but protected requests fail closed. No Supabase users or tenant assignments are provisioned by this repository change.

## Validation

The bootstrap runs both Rust checks and the Python parity suite against a disposable local PostgreSQL database. The current default branch does not contain an active GitHub Actions workflow, so automated CI qualification must not be assumed until the workflow is restored and exact-head checks complete. A successful Rust health/auth slice test alone is not evidence of full backend parity.

## Deployment and cutover

The root `Dockerfile` and live Render service remain on the existing Python runtime until Rust parity, security, staging, and recovery gates pass. The Render Blueprint's checks-gated setting does not by itself change the live service configuration.

Production cutover requires a reviewed Rust production image, verified `/health/ready` behavior and Render `PORT` binding, independent Rust/PostgreSQL/security review, staging qualification, backup/restore evidence, and explicit release approval. No remote migration or live deployment is authorized by ADR-008 alone.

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

The Rust backend currently implements service metadata, liveness/readiness, and OIDC-backed `GET /api/v1/me`. The existing Python/FastAPI implementation remains temporarily in the repository as a compatibility and behavioral-parity reference. Alembic remains the authoritative migration runner during the port.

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

## Development bootstrap

From the repository root, run:

```bash
./scripts/dev-env-setup.sh
```

The script generates a local-only ignored `.env` with random database passwords, starts the isolated PostgreSQL 18 Compose service, provisions separate administrator/migration/runtime roles, applies the existing Alembic migrations and least-privilege grants, then runs Python parity and Rust checks.

For VS Code/GitHub Codespaces, reopen in the Dev Container and run:

```bash
bash scripts/dev-env-setup.sh --in-container
```

The local database uses a new named volume, `arima-postgres-data-rust-roles`; the previous development volume is not removed. To inspect the variable contract, see [environment and secret contract](docs/operations/environment-variables.md). Do not copy local credentials into GitHub Actions or Render.

## API integration

The API prefix is `/api/v1`. The existing Python accounting and inventory routes are the parity contract; the Rust implementation has not ported those route groups yet. See [API integration contract](docs/integration/API-CONTRACT.md) for exact paths, headers, error semantics, and frontend wiring guidance.

The selected identity provider is the dedicated Supabase `arima` project. The Rust API derives the issuer from `SUPABASE_URL` (or accepts the exact `ARIMA_OIDC_ISSUER` override), verifies asymmetric JWT signatures from the Supabase JWKS endpoint, and expects audience `authenticated`. For tenant resolution, set `ARIMA_OIDC_TENANT_CLAIM=app_metadata.tenant_id`; this claim must be provisioned through a trusted Supabase Auth admin workflow and must match an active tenant plus issuer/subject identity mapping in the ARIMA application database. The API can start without OIDC configured, but protected requests fail closed. No Supabase users or tenant assignments are provisioned by this repository change.

## Validation

The bootstrap runs both Rust checks and the Python parity suite. CI separately exercises PostgreSQL-backed readiness and the Dev Container Compose smoke test. A successful Rust health/auth slice test alone is not evidence of full backend parity.

## Deployment and cutover

The root `Dockerfile` and live Render service remain on the existing Python runtime until Rust parity, security, staging, and recovery gates pass. The Render Blueprint's checks-gated setting does not by itself change the live service configuration.

Production cutover requires a reviewed Rust production image, verified `/health/ready` behavior and Render `PORT` binding, independent Rust/PostgreSQL/security review, staging qualification, backup/restore evidence, and explicit release approval. No remote migration or live deployment is authorized by ADR-008 alone.

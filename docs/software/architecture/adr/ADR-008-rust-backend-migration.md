# ADR-008: Migrate the ARIMA backend from Python to Rust

- Status: Accepted; migration in progress
- Date: 2026-12-01
- Supersedes: ADR-001 (Python/FastAPI async backend) as the target-language decision — ADR-001 was never committed here; the committed ADR series starts at ADR-008, and the superseded decision is summarized inline
- Scope: ARIMA backend runtime and server-side application code; frontend language is unchanged

## Context

The current implementation on the feature branch is Python 3.12, FastAPI, async SQLAlchemy, asyncpg, and Alembic. It contains tenant-scoped OIDC/RBAC foundations, forced PostgreSQL RLS, append-only audit controls, idempotency, double-entry accounting, and inventory stock/reservation controls. These behaviors are business-critical and must not be lost in a language migration.

## Decision

Rust is the canonical target language for the ARIMA backend. Use a modular monolith and preserve the existing HTTP, authentication, authorization, tenant-isolation, audit, idempotency, accounting, inventory, and database invariants.

Initial Rust stack:
- Rust 1.100.1, pinned in the repository-root `rust-toolchain.toml`; CI installs the same version and the `rustfmt` / `clippy` components.
- Axum + Tokio for the HTTP/runtime layer.
- SQLx with PostgreSQL for async database access and compile/test-time query validation where practical.
- Serde for serialization; tracing for structured observability.
- PostgreSQL remains the authoritative source of business truth. Existing SQL migrations and database-enforced constraints/RLS remain authoritative during the port.

## Migration and cutover policy

1. Port vertical slices into rust-api/; do not delete or weaken the Python implementation while Rust parity is incomplete.
2. Keep the existing Python API as the active compatibility baseline until Rust passes equivalent contract, PostgreSQL integration, RLS, OIDC/JWKS, RBAC, audit, idempotency, accounting, and inventory tests.
3. Reuse and preserve existing SQL migrations. Do not generate a second competing schema history or run migrations against Render during the port.
4. Add Rust CI and local development support before changing the production Docker entrypoint.
5. Switch the root Dockerfile and Render build only after parity, security review, staging qualification, backup/restore qualification, and explicit release approval.
6. Do not deploy, migrate a remote database, mutate secrets, or change live Render configuration as part of this ADR.

## Consequences

- Python is legacy/migration-only, not the target language.
- PR #11 is an open, non-draft migration contribution; it remains unmerged until exact-head Rust parity, security/domain review and release gates are complete.
- The first Rust slice must reproduce health/root behavior and establish build/test conventions; it is not a production-ready replacement.
- The Rust process requires `RUST_DATABASE_URL` or `DATABASE_URL`; an absent or empty database URL prevents startup. `/health/ready` returns HTTP 503 unless a live PostgreSQL `SELECT 1` succeeds; `/health/live` remains independent of database availability.
- Rust CI provisions an isolated PostgreSQL 18 service and exercises the database-backed readiness path. The Dev Container exposes a driver-native `RUST_DATABASE_URL` alongside the Python compatibility URL.
- Any API or schema behavior change requires a separately reviewed contract change, not an incidental rewrite.

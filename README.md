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
- The frontend stack is unchanged.

## Migration status

The Rust backend currently contains an initial API health/readiness slice. The existing Python/FastAPI implementation remains temporarily in the repository as a compatibility and behavioral-parity reference while business-critical functionality is ported and qualified.

**The migration is not complete.** Do not remove the Python implementation, change the production Docker entrypoint, or cut over the live Render service until Rust parity is demonstrated for:

- OIDC/JWKS authentication, tenant identity, RBAC, and forced PostgreSQL RLS.
- Transaction boundaries, tenant context, append-only audit events, and idempotency.
- Double-entry accounting and inventory movement/reservation invariants.
- Existing API contracts, error behavior, readiness, observability, and recovery.
- PostgreSQL integration tests under the dedicated non-owner `NOBYPASSRLS` runtime role.

Python references in the current repository are migration-only unless a specific operational dependency is documented. The previous Python-first decision is historical and superseded; Git history is retained.

## Database and security guardrails

- PostgreSQL owns business and financial state.
- Keep the existing SQL migration lineage and database-enforced constraints/RLS authoritative during the port. Do not create a competing schema history.
- Separate the API runtime role from the migration-owner role. The runtime role must be non-superuser, `NOBYPASSRLS`, and must not own protected tables.
- Tenant context must be transaction-scoped and safely reset across pooled connections.
- Financial and inventory writes must be tenant-scoped, permission-checked, idempotent, and audited in the same transaction.
- Posted journals, stock movements, and audit records must remain immutable.
- Redis, if introduced, is for cache/coordination—not financial truth.
- AI integrations must not bypass business policy or authoritative commits.
- No production credentials or secrets belong in Git.

## Development and validation

During the migration, run both the Rust checks and the Python parity suite. Python checks are retained to protect existing behavior; they do not make Python the target runtime.

From the repository root:

```bash
cargo fmt --manifest-path rust-api/Cargo.toml -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml

python -m pip install -r requirements-dev.txt
ruff check app migrations tests
alembic upgrade head
pytest
```

The CI workflow also exercises PostgreSQL-backed readiness and the Dev Container Compose smoke test. A successful Rust health-slice test alone is not evidence of full backend parity.

## Deployment and cutover

The root `Dockerfile` and live Render service remain on the existing Python runtime until the Rust parity, security, staging, and recovery gates pass. The Render Blueprint's checks-gated setting does not by itself change the live service configuration.

Production cutover requires a reviewed Rust production image, verified `/health/ready` behavior and Render `PORT` binding, independent Rust/PostgreSQL/security review, staging qualification, backup/restore evidence, and explicit release approval. No remote migration or live deployment is authorized by ADR-008 alone.

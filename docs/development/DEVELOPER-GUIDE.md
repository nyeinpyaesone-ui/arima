# Developer guide

## Supported repository model

The Rust/Axum crate in `rust-api/` is the canonical backend target. The Python/FastAPI implementation in `app/` remains available for compatibility and behavioral parity while the migration is incomplete. PostgreSQL is authoritative. Alembic under `migrations/` remains the only schema migration history during the port.

Repository map and ownership rules: [Repository structure](../architecture/repository-structure.md).

## Local setup

Run the repository bootstrap from the root:

```bash
./scripts/dev-env-setup.sh
```

Inside the configured Dev Container:

```bash
bash scripts/dev-env-setup.sh --in-container
```

Use `.env.example` as the variable-name contract. The bootstrap creates local-only credentials in an ignored `.env`; never copy real credentials into source files, issue descriptions, logs or commits. Do not run remote migrations from local setup or CI.

## Rust validation

From the repository root:

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --all-targets
```

Use the pinned `rust-toolchain.toml` and committed `rust-api/Cargo.lock`. Do not update dependencies or toolchain versions incidentally during a file-organization change.

## Python compatibility and database validation

Run the existing repository bootstrap/qualification path and Python tests using the repository's pinned environment. The parity suite is a compatibility gate, not an endorsement of Python as the target backend.

- Keep Alembic as the single schema history.
- Validate the complete migration chain against a disposable PostgreSQL instance.
- Verify the runtime role is non-superuser, `NOBYPASSRLS`, and does not own protected tables.
- Include tenant-isolation, permission-denial, duplicate/idempotency and transaction rollback cases for sensitive operations.
- Never point qualification scripts at production.

## Change discipline

- Keep changes inside the existing branch/PR scope and avoid parallel branches for the same work.
- Preserve API paths, request/response semantics, tenant boundaries, financial invariants and migration history.
- Do not introduce Redis, a broker, microservices, frontend scaffolding or a worker deployment without an accepted requirement and ADR.
- Do not claim outbox delivery is complete: persistence/enqueue is present, but dispatcher, durable worker claims, delivery signing, replay protection, bounded retries and dead-letter recovery remain outstanding.
- Do not switch the root production Dockerfile or Render runtime until parity, security, staging, backup/restore, rollback and explicit release approval are complete.
- Never commit secrets, local `.env`, tokens, production dumps, build outputs or generated credentials.

## Pull request evidence

Every change should identify its scope and affected contracts, migration impact, validation commands and exact results, security/tenant impact, rollback approach and known unimplemented capabilities. CI status must be checked against the exact head SHA. A queued or pre-job-failed workflow is not a passing test result.

## Reference

- [Target architecture](../architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure](../architecture/repository-structure.md)
- [Coding standards](CODING-STANDARDS.md)
- [API contract](../integration/API-CONTRACT.md)
- [Environment and secret contract](../operations/environment-variables.md)
- [Implementation roadmap](../operations/ERP-IMPLEMENTATION-ROADMAP.md)

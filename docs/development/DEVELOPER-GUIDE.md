# Developer guide

## Repository and runtime model

- `rust-api/` is the canonical Rust/Axum backend target.
- `app/` remains the Python/FastAPI compatibility and behavioral-parity reference until cutover approval.
- PostgreSQL is authoritative. `migrations/` and Alembic remain the single schema migration lineage; SQLx is the Rust data-access layer.
- The current repository is a modular monolith. Do not introduce a broker, microservices, Kubernetes or a frontend placeholder without an accepted requirement and architecture decision.

## Local workspace

The Dev Container initializes local-only credentials in the ignored `.devcontainer/.env`. On the host:

```bash
bash scripts/dev-env-setup.sh --generate-env-only
```

Then reopen the repository in the Dev Container. Its post-create command runs:

```bash
bash scripts/dev-env-setup.sh --in-container
```

The bootstrap provisions separate local admin, runtime, migration and outbox-worker roles, applies the existing Alembic migration lineage, applies least-privilege grants and runs Python/Rust qualification. It never targets a remote database. Do not delete the local credential file while retaining its PostgreSQL volume; restore the matching credential file instead.

## Local Git hooks

Install the optional staged-change and commit-subject checks with `bash scripts/install-git-hooks.sh`. See the [Git hooks guide](git-hooks.md) for scope, uninstall and bypass policy. These local checks do not replace CI qualification.

## Rust validation

Run from the repository root:

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
```

The root `rust-toolchain.toml` pins the Rust toolchain; `rust-api/Cargo.lock` is committed and all qualification/build paths use locked dependency resolution.

## Local API and PostgreSQL

The Dev Container Compose stack starts the database and development workspace. Start the API inside the workspace with:

```bash
PORT=8000 RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo run --manifest-path rust-api/Cargo.toml --bin arima-api
```

The API binds to the configured `PORT`; local development forwards port 8000. Readiness and authentication behavior are qualified by the CI workflow. OIDC-protected routes remain fail-closed until a valid issuer, audience and JWKS configuration is supplied. For the dual-instance Nginx topology, host ports, runner commands and database safety details, see the [local Rust runtime guide](local-runtime.md).

## Optional outbox worker

The outbox worker is a separate Rust process and an opt-in Compose profile. Configure a valid HTTPS receiver and provide the webhook secret through the shell/approved secret manager; do not store the webhook secret in the committed repository or generated local environment file.

```bash
docker compose --profile outbox --env-file .devcontainer/.env --file .devcontainer/compose.yaml up -d outbox-worker
```

The worker uses the dedicated `arima_outbox_worker` principal and PostgreSQL leased claims, fencing tokens, bounded retry, dead-letter state and signed delivery. Delivery is at least once: the receiver must deduplicate by the stable event/idempotency identifier. Code and disposable-database tests do not replace staging verification of the real receiver, replay handling, crash recovery or delivery SLOs. See [outbox operations](../operations/outbox-worker.md).

## Database and compatibility validation

- Keep Alembic as the only migration authority.
- Run migration upgrade/downgrade/upgrade against disposable PostgreSQL.
- Verify runtime and worker roles are non-superuser and `NOBYPASSRLS`; neither may own protected business tables or bypass the worker function API.
- Test tenant isolation, permission denial, idempotency, duplicate delivery, transaction rollback and concurrency for sensitive operations.
- Run Python parity tests while the legacy runtime remains in scope.
- Never point local or CI qualification scripts at production.

## Change discipline

- Keep implementation on the existing scoped PR branch; avoid parallel branches for the same work.
- Preserve API contracts, tenant boundaries, financial invariants and migration history.
- Do not add dependencies or infrastructure merely to make the workspace appear more complete.
- Do not switch the production Dockerfile or the live Railway runtime until parity, security, staging, backup/restore, rollback, independent review and explicit cutover approval are complete.
- Never commit secrets, `.devcontainer/.env`, tokens, production dumps, build outputs or generated credentials.

## Pull-request evidence

Every change records its scope, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback approach and remaining gaps. Verify workflow status against the exact head SHA. Queued, skipped, startup-failed or stale-head workflows are not passing evidence.

## References

- [Target architecture](../architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure](../architecture/repository-structure.md)
- [Coding standards](CODING-STANDARDS.md)
- [API contract](../integration/API-CONTRACT.md)
- [Environment and secret contract](../operations/environment-variables.md)
- [v0.1.0 implementation roadmap](../operations/ERP-IMPLEMENTATION-ROADMAP.md)

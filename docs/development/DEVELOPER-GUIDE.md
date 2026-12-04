# Developer guide

## Prerequisites

- Git and GitHub access to `nyeinpyaesone-ui/arima`.
- VS Code with Dev Containers, or GitHub Codespaces.
- Docker Engine/Compose v2 for the local container workflow.
- No production credentials are required for local development.

## Bootstrap

From a clean checkout:

```bash
./scripts/dev-env-setup.sh
```

For an already-open Dev Container/Codespace:

```bash
bash scripts/dev-env-setup.sh --in-container
```

The bootstrap uses the repository's existing Compose PostgreSQL service, generates ignored local environment values, provisions separate administrator/migrator/runtime roles, applies the single Alembic migration lineage and least-privilege grants, then runs the configured parity and Rust checks. Read `docs/operations/environment-variables.md` before changing environment configuration.

Do not delete existing database volumes as a troubleshooting shortcut. Inspect the Compose project and volume names first; preserve user data.

## Run and validate

The Rust API source is under `rust-api/`. Use the repository bootstrap for the supported environment and run:

```bash
cd rust-api
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```

Run the Python parity suite from the repository root:

```bash
ruff check app migrations tests
alembic upgrade head
pytest
```

Run Compose configuration validation:

```bash
docker compose --file .devcontainer/compose.yaml config --quiet
```

The commands above are validation instructions, not evidence that the current PR head has passed. Use the exact-head GitHub Actions run and inspect each job's logs before reporting qualification.

## Database discipline

- Local migration target must be the isolated development database.
- Keep `DATABASE_URL`, `RUST_DATABASE_URL`, and `MIGRATION_DATABASE_URL` roles distinct as documented.
- Never run Alembic against production or shared staging without an approved migration plan and backup.
- Never connect the API as table owner, superuser or BYPASSRLS.
- Use transactions and tenant context for all domain operations.

## Adding a domain vertical slice

1. Read ADR-008, ADR-009, ADR-010 and the domain requirements.
2. Agree on domain ownership, state transitions, permissions, accounting impact and privacy classification.
3. Add a forward Alembic migration with tenant keys, RLS, constraints, indexes and grants.
4. Implement a domain application service and Axum routes; keep handlers thin.
5. Add OpenAPI schemas and stable errors.
6. Add audit, idempotency, approval and outbox behavior as required.
7. Test normal, invalid, cross-tenant, concurrent, retry and recovery paths against PostgreSQL.
8. Add CI and operational documentation; run exact-head qualification.
9. Update the roadmap only when acceptance evidence exists.

## Pull request rules

- Continue on the existing `feat/arima-platform-core` branch and PR #1; do not create duplicate feature branches.
- Keep PR #1 Draft until CI, independent review and required acceptance evidence pass.
- Do not remove required security/policy gates to make a run green.
- Do not mutate secrets, production services, live database schemas, branch protection or deployment settings without explicit authorization.
- Record exact commit SHA, changed files, test output and remaining gaps in the PR.

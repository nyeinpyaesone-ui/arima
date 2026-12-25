# Coding standards

## Rust application

- Use stable Rust pinned by the repository toolchain; format with `cargo fmt --all -- --check` and lint with `cargo clippy --all-targets --all-features -- -D warnings`.
- Keep HTTP handlers thin. Put domain rules in typed application services; put SQL and transaction composition in explicit repositories/services.
- Use explicit error enums and map them to the shared HTTP error contract. Do not unwrap/expect on untrusted input or production request paths.
- Avoid floating-point types for money, rates, stock quantities or payroll values. Use exact decimal representations and explicit rounding policies.
- Use typed IDs and validated domain value objects for money, currency, dates, units and state transitions where they reduce invalid states.
- Do not hold a database transaction across network calls. Use an outbox for external delivery.
- Make tenant context and permission checks explicit. Never trust a tenant ID supplied by the request as authorization.
- Bound SQL pool size, request body size, timeouts, retries and external calls. Emit structured tracing without personal data, credentials or tokens.
- The crate in `rust-api/` is bin-only (no lib target); `cargo clippy -D warnings` therefore fails on unused `pub` items — not-yet-wired scaffolding needs targeted `#[allow(dead_code)]` plus tests.
- Use exactly one `jsonwebtoken` crypto backend (`rust_crypto`); key constructors return `Result` — propagate, do not `unwrap` on production paths.

## Database and migrations

- Alembic remains the single schema migration history during the Rust port. Do not introduce SQLx migrations in parallel.
- Every migration must have a single parent revision, explicit ownership, deterministic upgrade behavior and a tested downgrade or documented irreversible rationale.
- Tenant-owned tables require tenant keys, forced RLS, tenant-aware uniqueness/FKs/indexes, and runtime-role grants.
- Prefer database constraints and transactions over application-only validation for invariants that must never be violated.
- Use NUMERIC for exact amounts, explicit currency codes, UTC timestamps, and effective-dated policy data.
- Never edit a migration that has already been applied in a shared environment; add a forward correction migration.
- Do not run remote migrations from CI or developer bootstrap.
- Downgrade SQL must use `ALTER TABLE ... DROP CONSTRAINT IF EXISTS` and `ALTER TABLE ... DROP COLUMN IF EXISTS` — PostgreSQL rejects bare `DROP CONSTRAINT ... ON table` / `DROP COLUMN ... ON table`.
- SQLx is Postgres-only (`default-features=false`, no `query!`). `sqlx::query` requires `SqlSafeStr`; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.

## API and integrations

- Version REST resources under `/api/v1`; keep route names resource-oriented and stable.
- Every route must be described in OpenAPI 3.1 and covered by request/response contract tests.
- Mutations require authorization, tenant scope, transaction boundary, audit, and idempotency when retryable.
- Use stable error codes; do not expose SQL or internal exception text.
- Webhook consumers must verify HMAC signatures, timestamps and event IDs; handlers must be idempotent.
- MCP tools must reuse application services and caller authorization. No direct SQL tools or hidden privileged identity.
- `api/openapi.yaml` is the contract. The coverage script textually matches Rust `.route(...)` method+path only; it never starts the server and does not validate schemas. `/api/v1/accounts` remains documented without a Rust route.
- Business routes omit `/api/v1` in `.route(...)`; `main.rs` nests them under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`, `/metrics`) are top-level.

## Security and privacy

- Never commit secrets, tokens, personal data, production dumps or local environment files.
- Keep access tokens short-lived; rely on the configured OIDC provider for refresh lifecycle unless a separate ADR approves otherwise.
- Apply least privilege, fail-closed authorization, safe CORS allowlists, TLS at ingress, and managed encryption at rest.
- Audit sensitive mutations and privileged reads/exports as policy requires. Audit payloads must not duplicate unnecessary sensitive fields.
- Treat GDPR/SOC 2/ISO 27001 as control obligations requiring operational evidence, not a claim conferred by source code.
- SHA-256 hex digests are zero-padded to 64 lowercase characters (`{:02x}` per byte); encoding changes silently break replay and signed claims.

## Tests and review

- Add unit tests for pure rules, PostgreSQL integration tests for persistence/RLS/transactions, and API contract tests for externally visible behavior.
- Include negative permission, cross-tenant, duplicate/idempotency, concurrency and failure-recovery cases for sensitive operations.
- Do not mock away the database invariant under test.
- CI must run format, lint, compile, tests, migration checks, Dev Container smoke and security checks without weakening existing required gates.
- Every PR describes changed behavior, migration impact, test commands/results, security/privacy impact, rollback path and unimplemented scope.

# Repository structure and ownership

## Architectural rules

ARIMA is a Rust/Axum modular monolith with PostgreSQL as the authoritative business store. The Python/FastAPI application remains a compatibility and behavioral-parity reference until Rust parity, security, recovery and release gates are approved. Alembic is the single schema migration lineage during this transition.

- Keep domain capabilities inside the modular monolith; do not create services or deployment units without an accepted ADR and measured need.
- Keep HTTP transport, application/domain rules, persistence and external adapters separated by responsibility.
- Keep tenant authorization, audit, idempotency and transaction boundaries explicit for every sensitive mutation.
- Redis and message brokers are optional future infrastructure, not current dependencies or sources of business truth.
- Do not add a separate frontend stack/tree, generated scaffolding or placeholder packages; the embedded vanilla preview lives in `web/` and is served at `/app/`.
- Do not move or rename migration files, runtime entrypoints, CI scripts or deployment manifests as a documentation-only organization task.

## Current repository map

| Path | Ownership and purpose | Status |
|---|---|---|
| `rust-api/` | Canonical Rust backend crate, lockfile and Rust container build | Active target |
| `rust-api/src/main.rs` | Axum composition root, shared application state, health/startup/readiness/metrics endpoints and route registration | Active |
| `rust-api/src/observability.rs`, `logging.rs`, `contract.rs` | Request correlation, structured JSON logging, internal metrics and shared error contract | Active |
| `rust-api/src/auth.rs` | OIDC/JWKS authentication and tenant identity boundary | Active foundation |
| `rust-api/src/finance*.rs`, `invoice_posting.rs`, `settlement.rs`, `treasury.rs` | Finance, ledger posting, settlement and treasury capabilities | Rust port in progress |
| `rust-api/src/inventory.rs`, `stock_ops.rs`, `procurement/`, `fulfillment/`, `commerce.rs`, `pos*.rs`, `operations.rs`, `org_inventory_setup.rs` | Operational and ERP domain capabilities (`procurement/` and `fulfillment/` are split per flow: suppliers/purchase orders/goods receipts and shipments/returns) | Rust port in progress |
| `rust-api/src/domain.rs`, `erp_extensions.rs` | Shared domain contracts and extension/outbox persistence routes | Active; outbox worker entrypoint is `rust-api/src/bin/outbox-worker.rs` |
| `web/` | Embedded dependency-free browser preview served at `/app/` | Preview; limited workflow screens, not a production frontend |
| `app/` | Existing Python/FastAPI compatibility implementation and parity baseline | Retained; not the target runtime |
| `migrations/` | Alembic environment and ordered PostgreSQL schema history | Authoritative during migration |
| `supabase/` | Supabase project configuration, source-controlled auth hook migration and database tests | Identity integration assets; remote application is separate |
| `tests/` | Python compatibility, API, tenant and database qualification tests | Active |
| `scripts/dev-env-setup.sh` | Reproducible local/Dev Container bootstrap | Active |
| `scripts/db/` | Local database role provisioning, grants and security verification SQL | Active |
| `scripts/operations/` | Operator-only audited outbox dead-letter requeue and fail-closed staging deploy preflight | Active |
| `scripts/qualification/` | Rust/PostgreSQL, OpenAPI, RLS catalog, retention, outbox and recovery qualification entrypoints | Active |
| `k8s/staging/` | Staging Kustomize template with deliberate zero-digest placeholders and NetworkPolicy prerequisite; never deployable as checked in | Staging preparation only |
| `rust-api/Dockerfile`, `Dockerfile.outbox-worker` | Hardened Rust API and outbox worker images (numeric UID 10001, OCI labels, read-only contract) | Active build artifacts |
| `.github/workflows/`, `.github/security-exceptions.md` | Pull-request/push qualification, release identity, pinned security scans and documented exception policy | Active |
| `.devcontainer/` | Isolated development environment and Compose topology | Active |
| `docs/architecture/adr/` | Accepted architecture decisions and their history | Canonical decisions |
| `docs/architecture/` | Target architecture, boundaries, transaction/RLS/module audits and repository map | Architecture documentation |
| `docs/development/` | Developer setup, coding and contribution rules | Developer documentation |
| `docs/integration/` | API contracts, domain requirements and provider integration contracts | Integration documentation |
| `docs/operations/` | Roadmap, runbooks, environment contracts and delivery handoffs | Operational documentation |
| Root `Dockerfile` | Current production deployment configuration (Railway production environment `ARIMA Ops / production`; the former Render service `arima-platform-api-5tmh` was removed from GitHub Environments on 2026-12-12 after the owner-confirmed cutover; `render.yaml` was removed in #37 — see the Railway cutover checklist in `docs/operations/environment-variables.md`) | Still Python; do not switch during parity work |
| Root `requirements*.txt`, `pyproject.toml`, `alembic.ini` | Python compatibility tooling and Alembic configuration | Retained until approved cutover |

## Target Rust source organization

ADR-012 keeps the single crate and flat `rust-api/src/*.rs` layout for v0.1.0. The following is a logical ownership model, not a claim that these directories exist or should be created now; re-review is no later than 2027-06-30. Move modules only as a separately tested refactor that preserves route contracts and compile-time visibility.

- `api/`: router composition, transport DTOs, middleware and HTTP error mapping (current: `main.rs`, `contract.rs`).
- `identity/`: OIDC/JWKS, principals, tenant resolution and authorization adapters (current: `auth.rs`, `domain.rs`).
- `domains/<context>/`: bounded-context application services, domain types and repository contracts (current: flat domain modules; table ownership in ADR-013).
- `infrastructure/postgres/`: SQLx repositories, transaction composition and database adapters (current: embedded in domain modules under the transaction-boundaries rules).
- `integrations/`: external provider clients and inbound/outbound adapter contracts (current: outbox worker and AI provider modules; no repository-hosted inbound receiver per ADR-015).
- `workers/`: only the standalone outbox worker (`rust-api/src/bin/outbox-worker.rs`) exists today; another worker/deployable requires an accepted ADR.
- `observability/`: shared tracing, metrics and health instrumentation (current: `observability.rs`, `logging.rs`).

Do not create empty directories or move modules solely to make the tree resemble this target. Each extraction must keep the modular monolith deployable and have tests proving unchanged behavior; module-pattern exceptions are recorded in `docs/architecture/module-pattern-audit.md`.

## File and naming conventions

- Rust: snake_case source files and modules; domain names should express business capability, not framework layers.
- Python: preserve existing import/package paths during parity work.
- Migrations: retain the existing numbered Alembic lineage; never rename or reorder applied revisions.
- Architecture decisions: `docs/architecture/adr/ADR-NNN-short-title.md`; accepted decisions are append-only in spirit—supersede with a new ADR rather than silently rewriting history.
- Contracts: place API/provider contracts in `docs/integration/`; operational procedures and variable catalogs in `docs/operations/`.
- Workflows and scripts: keep automation in `.github/workflows/` and reusable executable entrypoints in `scripts/`; avoid duplicated shell logic.
- Names should be lowercase kebab-case for Markdown documents except established ADR filenames.

## Change and relocation policy

1. Search imports, workflow references, Docker/Render paths, Dev Container mounts, scripts, docs links and migration dependencies before moving a file.
2. Use a single reviewed change for each coherent move; update all references in the same commit.
3. Preserve file history with Git rename detection; never delete and recreate applied migration revisions.
4. Run formatting, Rust compile/tests, Python parity tests, migration checks, script shell validation and relevant container/CI checks after structural changes.
5. Keep generated output, local environments, secrets, database dumps and build artifacts out of version control.
6. Do not change production entrypoints or remote resources as a consequence of repository organization.

## Related documents

- [Target architecture](ARIMA-TARGET-ARCHITECTURE.md)
- [Transaction boundaries](transaction-boundaries.md)
- [Module-pattern audit](module-pattern-audit.md)
- [RLS and runtime-role audit](rls-audit.md)
- [ADR-008: Rust backend migration](adr/ADR-008-rust-backend-migration.md)
- [ADR-009: ERP domain modules](adr/ADR-009-erp-domain-modules.md)
- [ADR-010: API contracts and integrations](adr/ADR-010-api-contracts-and-integrations.md)
- [ADR-011: Kubernetes staging platform](adr/ADR-011-kubernetes-staging-platform.md)
- [ADR-012: Rust module layout](adr/ADR-012-rust-module-layout.md)
- [ADR-013: single public schema](adr/ADR-013-schema-per-domain.md)
- [ADR-014: release, container and staging policy](adr/ADR-014-release-container-staging-policy.md)
- [ADR-015: inbound webhook receiver scope](adr/ADR-015-inbound-webhook-receiver-scope.md)
- [Coding standards](../development/CODING-STANDARDS.md)
- [Developer guide](../development/DEVELOPER-GUIDE.md)

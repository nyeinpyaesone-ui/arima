# Repository structure and ownership

## Architectural rules

ARIMA is a Rust/Axum modular monolith with PostgreSQL as the authoritative business store. The Python/FastAPI application remains a compatibility and behavioral-parity reference until Rust parity, security, recovery and release gates are approved. Alembic is the single schema migration lineage during this transition.

- Keep domain capabilities inside the modular monolith; do not create services or deployment units without an accepted ADR and measured need.
- Keep HTTP transport, application/domain rules, persistence and external adapters separated by responsibility.
- Keep tenant authorization, audit, idempotency and transaction boundaries explicit for every sensitive mutation.
- Redis and message brokers are optional future infrastructure, not current dependencies or sources of business truth.
- Do not add a separate frontend framework stack/tree, generated scaffolding or placeholder packages; the dependency-free preview lives in `web/`. ADR-017 approves only the separate nginx container in `web/Dockerfile` that serves the preview at `/app/` and proxies same-origin API paths.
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
| `rust-api/src/domain.rs`, `erp_extensions.rs`, `rust-api/src/bin/outbox-worker.rs` | Shared domain contracts, extension/outbox persistence routes and standalone worker entrypoint | Active |
| `app/` | Existing Python/FastAPI compatibility implementation and parity baseline | Retained; not the target runtime |
| `web/` | Dependency-free browser preview assets, embedded in the Rust API and packaged as the separate nginx frontend container (`web/Dockerfile`, ADR-017) | Preview; separate deployment container, not a production SPA |
| `api/openapi.yaml` | Versioned OpenAPI description for the public HTTP contract; keep route coverage and release metadata checks aligned | Active contract |
| `integrations/php-client/` | Separately versioned PHP client integration and its tests; not part of the Rust API crate | Active integration |
| `migrations/` | Alembic environment and ordered PostgreSQL application-schema history | Authoritative during migration |
| `tests/` | Python compatibility, API, tenant and database qualification tests | Active |
| `scripts/dev-env-setup.sh` | Reproducible local/Dev Container bootstrap | Active |
| `scripts/db/` | Local database role provisioning, grants and security verification SQL | Active |
| `scripts/qualification/` | Rust/PostgreSQL and recovery qualification entrypoints | Active |
| `.github/workflows/` | Pull-request/push qualification, reusable integration workflows and release automation | Active |
| `.devcontainer/` | Dev Container definition, image and Compose development topology | Active |
| `k8s/staging/` | Kubernetes staging manifests and deployment configuration | Staging delivery |
| `nginx/` | Reverse-proxy configuration for the local multi-instance runtime | Active local runtime |
| Root `Dockerfile`, `rust-api/Dockerfile`, `Dockerfile.outbox-worker`, `web/Dockerfile` | Distinct Python compatibility API, Rust API, Rust outbox-worker and nginx frontend image builds | Separate runtime paths |
| Root `pyproject.toml`, `requirements*.txt`, `.python-version`, `alembic.ini` | Python compatibility/test dependencies, pinned interpreter and Alembic configuration | Transitional toolchain |
| `docs/software/architecture/adr/` | Accepted architecture decisions and their history | Canonical decisions |
| `docs/software/architecture/` | Target architecture, boundaries and repository map | Architecture documentation |
| `docs/agents/` | Developer setup, local runtime, coding and contribution rules | Developer documentation layer |
| `docs/software/integration/` | API contracts, domain requirements and provider integration contracts | Integration documentation |
| `docs/software/operations/` | Roadmap, runbooks, environment contracts and delivery handoffs | Operational documentation |
| `docs/software/user/` | End-user guidance and evaluation notes | User documentation |
| `docs/software/examples/` | Reference example files (Compose override, example migration) | Examples |

## Target Rust source organization

ADR-012 keeps the single crate and flat `rust-api/src/*.rs` layout for v0.1.0. The following is a logical ownership model, not a claim that these directories exist or should be created now; re-review is no later than 2027-06-30. Move modules only as a separately tested refactor that preserves route contracts and compile-time visibility.

- `api/`: router composition, transport DTOs, middleware and HTTP error mapping (current: `main.rs`, `contract.rs`).
- `identity/`: OIDC/JWKS, principals, tenant resolution and authorization adapters (current: `auth.rs`, `domain.rs`).
- `domains/<context>/`: bounded-context application services, domain types and repository contracts (current: flat domain modules; table ownership in ADR-013).
- `infrastructure/postgres/`: SQLx repositories, transaction composition and database adapters (current: embedded in domain modules under the transaction-boundaries rules).
- `integrations/`: external provider clients and inbound/outbound adapter contracts (current: outbox worker and AI provider modules; no repository-hosted inbound receiver per ADR-015).
- `workers/`: only the standalone outbox worker (`rust-api/src/bin/outbox-worker.rs`) exists today; another worker/deployable requires an accepted ADR.
- `observability/`: shared tracing, metrics and health instrumentation (current: `observability.rs`, `logging.rs`).

Do not create empty directories or move modules solely to make the tree resemble this target. Each extraction must keep the modular monolith deployable and have tests proving unchanged behavior; module-pattern exceptions are recorded in `docs/software/architecture/module-pattern-audit.md`.

## File and naming conventions

- Rust: snake_case source files and modules; domain names should express business capability, not framework layers.
- Python: preserve existing import/package paths during parity work.
- Migrations: retain the existing numbered Alembic lineage; never rename or reorder applied revisions.
- Architecture decisions: `docs/software/architecture/adr/ADR-NNN-short-title.md`; accepted decisions are append-only in spirit—supersede with a new ADR rather than silently rewriting history.
- Contracts: place API/provider contracts in `docs/software/integration/`; operational procedures and variable catalogs in `docs/software/operations/`.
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
- [ADR-017: separate frontend container](adr/ADR-017-separate-frontend-container.md)
- [Coding standards](../../agents/CODING-STANDARDS.md)
- [Developer guide](../../agents/DEVELOPER-GUIDE.md)

## Organization policy and safe cleanup

The repository is organized by runtime boundary and responsibility, not by file extension. Preserve these established top-level boundaries:

- **Runtime code:** `app/` (Python compatibility implementation), `rust-api/` (Rust target), and `web/` (browser preview assets and separate frontend container).
- **Contracts and integrations:** `api/` and `integrations/`.
- **Data lineage:** `migrations/` for the application Alembic history.
- **Delivery and local infrastructure:** `.github/workflows/`, `.devcontainer/`, `k8s/`, and `nginx/`.
- **Engineering automation:** `scripts/`, with database, CI and qualification tasks grouped by purpose.
- **Documentation:** `docs/`, grouped by audience and operational responsibility.

Do not create generic catch-all folders such as `misc/`, `archive/`, `old/` or `config/` merely to reduce root entries. Root-level build and package manifests remain at the root when tools expect them there.

### Cleanup and relocation gates

Before any move, rename, consolidation or deletion:

1. Classify the file as active source, executable entrypoint, authoritative contract, migration history, generated output, fixture, or retired documentation.
2. Search references in imports, Cargo/Python manifests, Docker build contexts, Compose mounts, workflows, scripts, deployment manifests, tests and documentation.
3. For migration revisions, preserve the existing Alembic identifiers and dependency graph; never rename or reorder applied revisions.
4. For runtime and deployment files, preserve entrypoints and paths unless a separately reviewed implementation change proves compatibility.
5. For duplicate or historical documents, compare their unique information with the canonical owner before retiring them. A filename or age alone is not evidence that a file is disposable.
6. Make one coherent, reviewable relocation set; update references in the same change and retain Git rename history.
7. Run the checks required by the affected boundary. Documentation-only map changes do not claim application qualification.

### Known review candidates (not approved for deletion)

- `docs/software/operations/history/MASTER-IMPLEMENTATION-PLAN.md` and `docs/software/operations/history/REMAINING-IMPLEMENTATION-PLAN.md` are retired planning snapshots retained for traceability only. The roadmap remains the live delivery source.
- Root-level manifests and configuration are not automatically misplaced. Their location may be required by Cargo, Python packaging, Docker, Alembic, GitHub Actions or deployment tooling.

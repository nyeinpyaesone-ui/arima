# ARIMA ERP Operations Platform

ARIMA is an enterprise resource planning (ERP) platform for coordinating core business operations and financial workflows across procurement, inventory, sales, fulfillment, point of sale (POS), and accounting.

The project is being developed as a **Rust-based modular monolith**, with PostgreSQL as the system of record. The current delivery objective is the **v0.1.0 MVP**: establish reliable, tenant-aware business workflows and the controls needed to operate them safely.

> [!IMPORTANT]
> **Project maturity:** ARIMA is under active development and is not production-ready. v0.1.0 is a delivery target, not a release or readiness declaration. Selected Rust API and browser workflows are implemented, but end-to-end domain qualification, security verification, operational recovery, and production cutover gates remain outstanding. The production container still uses the Python/FastAPI compatibility runtime.

## Product scope

The v0.1.0 delivery scope connects the following ERP capabilities:

| Business area | Scope |
| --- | --- |
| Procurement | Supplier records, purchase orders, approvals, goods receipts, supplier returns, and invoice matching |
| Inventory | Stock movements, reservations, transfers, adjustments, and reconciliation |
| Sales and fulfillment | Customer and sales-order workflows, shipment processing, and sales returns |
| POS and payments | Session and tender controls, settlement verification, and payment reconciliation |
| Finance | Invoices, receipts, payments, journal posting, treasury foundations, and financial reconciliation |
| Platform controls | Tenant isolation, role-based access control, audit history, idempotency, API contracts, and durable integration events |

This table describes the intended MVP scope; it does not imply that every workflow is implemented or has passed qualification. The [implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md) is the source of truth for delivery progress, remaining work, and acceptance gates.

### Out of scope for the current MVP

Human resources and payroll, manufacturing and MRP, a full CRM suite, advanced forecasting, autonomous AI-driven business execution, multi-region operation, and a microservices decomposition are not part of the current v0.1.0 objective. Reconsider these capabilities only through an agreed requirement and architecture decision.

## Project status and implementation boundaries

The repository contains active Rust implementation work across several ERP domains. The current browser preview connects selected Procurement, Sales & Fulfillment, and Finance workflows to the Rust API. Other screens and dashboard values may still be illustrative. Source code, route registration, or a browser screen alone is not evidence that a complete business process is ready for production.

The current migration and delivery boundaries are deliberate:

- **Rust is the backend development target.** The Axum API is the current implementation focus and is organized as a modular monolith.
- **Python remains in the delivery path.** The compatibility implementation in <code>app/</code> is retained for behavioral comparison, and the root <code>Dockerfile</code> still builds the Python/FastAPI production container. Do not remove or bypass it before the approved migration and cutover gates pass.
- **PostgreSQL migrations remain governed by Alembic.** The existing <code>migrations/</code> history is authoritative during the Rust transition. The separate <code>supabase/migrations/</code> lineage is for Supabase-specific Auth/RLS configuration; it is not a replacement for the application schema history.
- **The current browser client is a preview.** <code>web/</code> contains dependency-free HTML, CSS, and JavaScript embedded by the Rust API at <code>/app/</code>. It is not yet a complete production frontend or production-grade login/session experience.
- **Supabase tenant-claim provisioning is not enabled.** The local tenant-claim hook remains disabled pending trusted membership provisioning and reconciliation. CI qualification does not activate a hosted hook or provision hosted users.
- **Deployment manifests are not deployment evidence.** Kubernetes and other delivery artifacts do not establish that a production deployment exists or has passed acceptance.

Do not change a live runtime, apply hosted migrations, enable remote Auth hooks, rotate or edit production configuration, or perform a production cutover as part of ordinary feature development.

## Architecture

| Layer | Current implementation and responsibility |
| --- | --- |
| API | Rust, edition 2024, Axum, Tokio, Serde, and SQLx; one deployable modular monolith |
| Data store | PostgreSQL is authoritative for business, tenant, financial, audit, and integration state |
| Schema management | Existing Alembic migration history; SQLx provides Rust data access |
| Identity | OIDC/JWKS token validation; Supabase is the intended identity provider |
| Authorization | Tenant-aware RBAC, trusted tenant identity, transaction-scoped tenant context, and PostgreSQL row-level security (RLS) |
| Browser client | Embedded HTML/CSS/JavaScript preview served by the Rust API at <code>/app/</code> |
| Compatibility runtime | Python 3.12 and FastAPI in <code>app/</code>, retained during the migration and parity period |
| Background delivery | PostgreSQL transactional outbox with a separate Rust worker |
| API contract | OpenAPI document at <code>api/openapi.yaml</code> |

The architecture is intentionally a modular monolith. New services, message brokers, infrastructure dependencies, or frontend build systems require an accepted architecture decision; they should not be introduced merely to make the repository resemble a target diagram.

### Security and data-integrity principles

These are system requirements. Their presence in this document does not, by itself, certify that every code path or environment has passed security qualification.

1. **Database authority:** PostgreSQL is the source of truth. Redis, if introduced, is limited to disposable caching or coordination and must not hold authoritative financial or inventory state.
2. **Least-privilege roles:** API runtime, migration owner, and outbox worker use separate database identities. Runtime and worker roles must be non-superuser, must not own protected business tables, and must not have <code>BYPASSRLS</code>.
3. **Trusted tenant context:** Resolve tenant identity from verified authentication and active membership. Apply tenant context transaction-locally for each tenant-scoped transaction; never rely on client-supplied tenant IDs or session-persistent state in pooled connections.
4. **Transactional mutations:** Commit business changes, audit records, idempotency state, and associated outbox events atomically when they represent one business action.
5. **Immutable business history:** Posted journals, settlements, stock movements, and audit history are corrected through explicit reversal or adjustment flows, not silent mutation.
6. **Fail-closed authorization:** Reject missing, invalid, expired, or untrusted identity, tenant, permission, payment, and settlement evidence.
7. **Bounded AI integration:** The optional AI coordinator is proposal-oriented and permission-bounded. Model output is not authorization and must not directly post journals, initiate payments, or mutate stock.
8. **Secret handling:** Keep credentials out of source control, browser assets, logs, and build artifacts. Use ignored local environment files for development and approved secret stores for hosted environments.

## Repository layout

| Path | Purpose |
| --- | --- |
| <code>rust-api/</code> | Rust/Axum API crate and outbox-worker binary |
| <code>app/</code> | Python/FastAPI compatibility implementation |
| <code>web/</code> | Embedded browser preview |
| <code>api/</code> | OpenAPI contract |
| <code>migrations/</code> | Authoritative Alembic application-schema history |
| <code>supabase/</code> | Supabase CLI configuration, Auth/RLS migrations, and tests |
| <code>integrations/</code> | External client integrations |
| <code>tests/</code> | Python parity and integration tests |
| <code>scripts/</code> | Development, database, and qualification utilities |
| <code>.devcontainer/</code> | Dev Container and local Compose configuration |
| <code>.github/workflows/</code> | CI and gated delivery workflows |
| <code>docs/</code> | Architecture, development, integration, and operations documentation |

See [repository structure and ownership](docs/architecture/repository-structure.md) for the detailed file-organization rules.

## Getting started

### Prerequisites

- Git
- Docker Engine with Docker Compose v2
- The Rust toolchain pinned in <code>rust-toolchain.toml</code>, including <code>rustfmt</code> and <code>clippy</code>
- The Python version pinned in <code>.python-version</code> for compatibility tests and migration tooling
- VS Code Dev Containers or GitHub Codespaces (recommended)

### Recommended: Dev Container

1. Clone the repository.
2. Generate local-only credentials on the host:

   ~~~bash
   bash scripts/dev-env-setup.sh --generate-env-only
   ~~~

3. Open or reopen the repository in its Dev Container. The configured post-create command runs:

   ~~~bash
   bash scripts/dev-env-setup.sh --in-container
   ~~~

The bootstrap prepares the local PostgreSQL database, creates separate development roles, applies the existing Alembic migration lineage, and runs the configured checks. Generated credentials are stored in the ignored <code>.devcontainer/.env</code>; never commit this file.

To use the repository's Compose-based API workflow, run:

~~~bash
bash scripts/arima-rust.sh up
~~~

This helper prepares the local stack, builds the Rust API, and starts the development API instances behind Nginx. Use <code>bash scripts/arima-rust.sh logs</code> to inspect logs and <code>bash scripts/arima-rust.sh down</code> to stop the API and Nginx containers while preserving the PostgreSQL volume.

### Run one Rust API process

After the local database is prepared and the API environment is available, start the API from the repository root:

~~~bash
PORT=8000 RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
~~~

Open the browser preview at:

~~~text
http://localhost:8000/app/
~~~

The API requires <code>RUST_DATABASE_URL</code> or <code>DATABASE_URL</code>. OIDC settings are environment-driven. The API may start without OIDC configured, but protected requests must fail closed until a valid issuer, audience, and JWKS configuration is available.

For the direct API's default bind port and the Compose/Nginx topology, see the [developer guide](docs/development/DEVELOPER-GUIDE.md) and [browser preview guide](web/README.md).

## Configuration

The complete environment-variable inventory and secret-handling rules are maintained in [Environment variables and secrets](docs/operations/environment-variables.md). The following variables are common entry points:

| Variable | Purpose |
| --- | --- |
| <code>RUST_DATABASE_URL</code> or <code>DATABASE_URL</code> | Rust API database connection |
| <code>MIGRATION_DATABASE_URL</code> | Alembic migration-owner connection |
| <code>ARIMA_OUTBOX_DATABASE_URL</code> | Dedicated outbox-worker database connection |
| <code>ARIMA_DB_ADMIN_URL</code> | Disposable/local database setup and qualification |
| <code>ARIMA_OIDC_ISSUER</code> or <code>SUPABASE_URL</code> | OIDC issuer configuration |
| <code>SUPABASE_JWKS_URL</code> | Optional explicit JWKS endpoint |
| <code>ARIMA_OIDC_AUDIENCE</code> | Expected token audience |
| <code>ARIMA_OIDC_TENANT_CLAIM</code> | Trusted signed tenant claim |
| <code>PORT</code> | HTTP bind port |

Do not put production credentials in local environment files, source code, test fixtures, frontend assets, pull-request comments, or documentation. The outbox worker also requires a configured HTTPS receiver and signing secret; see [outbox worker operations](docs/operations/outbox-worker.md).

## Development and validation

Run commands from the repository root and use the committed lockfile for Cargo operations:

~~~bash
# Rust formatting, linting, and tests
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features

# Release binaries
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

# API route-to-OpenAPI path coverage
bash scripts/qualification/check-openapi-coverage.sh

# PostgreSQL-backed Rust qualification
bash scripts/qualification/run-rust-qualification.sh

# Outbox worker database qualification
bash scripts/qualification/test-outbox-worker.sh

# Python compatibility and parity tests (after installing development dependencies)
.venv/bin/pytest
~~~

Some tests require configured database URLs and a disposable PostgreSQL instance. Tests that are skipped because their environment is absent are not passing evidence for the behavior they would have tested. In particular:

- A unit-only test run does not qualify PostgreSQL RLS, cross-tenant isolation, migrations, concurrency, or outbox recovery.
- The OpenAPI coverage script checks registered route method/path coverage. It does not validate full request/response schema parity.
- Outbox source code and local database tests do not replace staging verification of receiver-side deduplication, replay handling, crash recovery, or operational alerting.
- A green workflow on an earlier commit does not qualify a later change. Verify all required checks against the exact commit SHA under review.

See [AGENTS.md](AGENTS.md) for repository-specific commands and constraints, and the [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md) for review and qualification practices.

## API and browser integration

- Business API resources use the <code>/api/v1</code> prefix.
- The API contract is maintained in [api/openapi.yaml](api/openapi.yaml).
- The embedded browser preview is served by the Rust API at <code>/app/</code>; it does not require a separate Node build.
- The connected Procurement, Sales & Fulfillment, and Finance screens use an access token supplied by the user and held in page memory. The preview does not yet provide a complete production login/session experience.
- Dashboard figures and screens not connected to qualified API workflows may use demonstration fixtures.
- The readiness endpoint verifies API/database readiness; it does not prove tenant authentication or business-workflow qualification.

For endpoint and event semantics, see the [API contract](docs/integration/API-CONTRACT.md) and [ERP domain requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md).

## Release and production readiness

The intended delivery path is:

**Development → CI qualification → isolated staging → separately approved production release**

Production cutover requires evidence appropriate to the exact release candidate, including:

- Required v0.1.0 workflows implemented with reviewed business policies and contract behavior.
- PostgreSQL integration, RLS-negative, tenant-isolation, idempotency, concurrency, and recovery tests.
- Independent security, ERP-domain, and accounting review.
- Verified finance, inventory, procurement, POS, fulfillment, and settlement invariants.
- Outbox receiver deduplication, replay, crash/restart, and operator recovery evidence.
- Production-relevant telemetry, alerting, backup/restore, and migration-recovery exercises.
- A reviewed immutable release artifact, isolated staging acceptance, a rollback plan, and explicit release approval.

Until those gates are accepted, retain the existing Python production runtime and migration history. A source implementation, skipped test, deployment manifest, or successful health check is not production approval.

## Documentation

Start with these canonical references:

- [Documentation index](docs/README.md)
- [Target architecture and cutover gates](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure and ownership](docs/architecture/repository-structure.md)
- [Developer guide](docs/development/DEVELOPER-GUIDE.md)
- [Coding standards](docs/development/CODING-STANDARDS.md)
- [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md)
- [ERP implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)
- [Environment variables and secrets](docs/operations/environment-variables.md)
- [API contract](docs/integration/API-CONTRACT.md)
- [ERP domain requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md)

Read [AGENTS.md](AGENTS.md) before making repository changes. It contains the mandatory file-ownership, migration, testing, security, and Git/CI rules for contributors and coding agents.

## Contribution guidelines

- Keep the modular monolith and follow accepted architecture decisions.
- Preserve the existing Alembic migration history; never rewrite or reorder an applied revision.
- Make sensitive business changes tenant-scoped, permission-checked, idempotent, audited, and transactional.
- Update API contracts and relevant tests alongside implementation changes.
- Keep secrets, local credentials, database dumps, generated files, and build artifacts out of version control.
- Run the relevant checks and inspect the exact diff before committing.
- Do not merge, deploy, apply hosted migrations, or change production configuration without the required review and release approvals.

---

**ARIMA v0.1.0 is an actively developed ERP foundation.** Use the roadmap and exact-head qualification evidence—not documentation or source presence alone—to determine delivery and release status.

# ARIMA ERP Operations Platform

ARIMA is an enterprise resource planning platform for coordinating procurement, inventory, sales, fulfillment, point of sale (POS), and financial operations. The target architecture is a **Rust-based modular monolith** with PostgreSQL as the authoritative business and financial data store. The current delivery objective is MVP **v0.1.0**.

This README is the repository's orientation and getting-started guide. It is not a second implementation-status register or a substitute for the repository's engineering rules.

## Start here

Use the document that owns the information you need:

| Need | Authoritative reference |
| --- | --- |
| Current implementation progress, priorities, blockers, phase status, and acceptance gates | [ERP implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md) |
| Agent/contributor instructions, repository constraints, commands, and Git/CI discipline | [AGENTS.md](AGENTS.md) |
| Engineering workflow, review standards, and cross-cutting controls | [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md) |
| Accepted technical decisions | [Architecture decision records](docs/README.md#architecture-and-decisions) |
| File ownership and repository organization | [Repository structure](docs/architecture/repository-structure.md) |
| Documentation catalogue | [Documentation index](docs/README.md) |

When this README and a more authoritative reference appear to conflict, follow the applicable accepted decision, roadmap, or repository instruction—not this overview. Verify implementation claims against source, migrations, tests, workflows, and deployment configuration.

## Product scope

The v0.1.0 objective is to connect these business capabilities:

| Business area | Intended capability |
| --- | --- |
| Procurement | Suppliers, purchase orders, approvals, goods receipts, supplier returns, and invoice matching |
| Inventory | Stock movements, reservations, transfers, adjustments, and reconciliation |
| Sales and fulfillment | Customers, sales orders, shipments, and returns |
| POS and payments | Sessions, tenders, cash movements, settlement, and reconciliation |
| Finance and treasury | Invoices, receipts, supplier payments, journal posting, bank reconciliation, and financial reporting |
| Platform controls | Tenant isolation, RBAC, audit history, idempotency, API contracts, and durable integration events |

This table describes the intended product scope. It does not claim that every workflow is implemented, complete, or production-qualified. The roadmap is the single source for the current state and remaining acceptance work.

Capabilities outside the current MVP—including HCM/payroll, manufacturing/MRP, a broad CRM suite, advanced forecasting, autonomous AI execution, microservices, and multi-region operation—require an agreed requirement and architecture decision before being added to scope.

## Architecture at a glance

| Area | Repository responsibility |
| --- | --- |
| Rust API | `rust-api/` contains the Axum/Tokio/SQLx modular-monolith target. |
| Compatibility runtime | `app/` contains the Python/FastAPI compatibility implementation. The root `Dockerfile` still builds this runtime; the Rust API has a separate `rust-api/Dockerfile`. Runtime migration is governed by the roadmap and its cutover gates. |
| Business data | PostgreSQL is authoritative for business, financial, tenant, audit, and durable integration state. |
| Application schema | `migrations/` is the Alembic application-schema history. SQLx is the Rust data-access layer, not a second migration system. |
| Supabase integration | `supabase/` contains Supabase CLI configuration, integration-specific migrations, and qualification tests. It does not replace the Alembic application-schema history or the ERP's server-side authorization model. |
| Identity and authorization | OIDC/JWKS identity validation is combined with server-side identity/membership and permission records, tenant-scoped transactions, and PostgreSQL RLS. |
| Browser client | `web/` is a dependency-free HTML/CSS/JavaScript preview embedded and served by the Rust API at `/app/`. It is not a separate React/Vite frontend or a complete production login/session experience. |
| Background delivery | A separate Rust outbox worker delivers PostgreSQL outbox events. Delivery is at-least-once; receivers must deduplicate using the stable event identity. |
| Optional cache/coordination | Redis is optional and non-authoritative. It must not own financial or inventory truth, idempotency, or durable outbox delivery. |

Keep the modular-monolith boundary. A new service, broker, mandatory infrastructure dependency, frontend build system, or alternative schema-migration system requires a demonstrated need and an accepted architecture decision. See the [target architecture](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md) and [accepted ADRs](docs/README.md#architecture-and-decisions).

## Getting started

### Prerequisites

- Git
- Docker Engine with Docker Compose v2
- The Rust toolchain pinned in `rust-toolchain.toml`, including `rustfmt` and `clippy`
- The Python version pinned in `.python-version` for compatibility tests and migration tooling
- VS Code Dev Containers or GitHub Codespaces (optional, recommended for an editor-integrated workspace)

### Start the local Rust stack

Run from the repository root on the host with Docker Compose available:

```bash
bash scripts/arima-rust.sh up
```

The helper prepares the local Compose workspace and PostgreSQL database, provisions separate local database roles, applies the Alembic migration history, performs its configured checks, builds the Rust API, and starts two API instances behind Nginx.

Open the browser preview at [http://localhost:8080/app/](http://localhost:8080/app/). The Nginx readiness endpoint is [http://localhost:8080/health/ready](http://localhost:8080/health/ready); the direct API port is 8000.

To stop the API and Nginx services while preserving the local PostgreSQL volume:

```bash
bash scripts/arima-rust.sh down
```

The helper also provides `setup`, `build`, `check`, `run`, `start`, and `logs` commands. Run `bash scripts/arima-rust.sh` to see the usage summary. The setup script creates local-only credentials in the ignored `.devcontainer/.env`; do not commit that file or replace credentials for an existing database volume. See the [developer guide](docs/development/DEVELOPER-GUIDE.md) for workspace details.

## Configuration and secrets

The complete environment-variable inventory and secret-handling contract live in [docs/operations/environment-variables.md](docs/operations/environment-variables.md). Do not maintain a second variable inventory here.

Keep credentials in approved secret stores or ignored local development files. Never commit secrets, local credential files, database dumps, tokens, or production configuration. The API and outbox worker must use their dedicated least-privilege database identities; migration credentials must not be exposed to runtime processes.

## Development and validation

Use the committed `rust-api/Cargo.lock` and `--locked` for Cargo build, test, and qualification commands. The canonical repository-specific commands and prerequisites are maintained in [AGENTS.md](AGENTS.md) and the [developer guide](docs/development/DEVELOPER-GUIDE.md); do not copy a second command catalogue into this README.

A check only proves the behavior it actually executes. In particular:

- A test skipped because its database or other prerequisite is absent is not a passing integration test.
- Route-to-OpenAPI path coverage does not prove complete request/response schema conformance.
- A successful build, health check, migration, or deployment does not by itself qualify an ERP business lifecycle.
- Qualification evidence must apply to the exact commit being reviewed; an earlier green run does not qualify a later commit.

Follow the [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md) for change, review, and verification discipline.

## API and browser preview

- Business API resources use the `/api/v1` prefix.
- The API contract is maintained in [api/openapi.yaml](api/openapi.yaml).
- The embedded browser preview is served by the Rust API at `/app/` and does not require a separate Node build.
- The preview connects selected Procurement, Sales & Fulfillment, and Finance workflows to the Rust API; other screens and dashboard values may remain illustrative.
- The readiness endpoint checks API/database readiness. It does not prove user authentication or business-workflow qualification.

See the [browser preview guide](web/README.md), [API contract](docs/integration/API-CONTRACT.md), and [ERP domain requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md) for the actual preview behavior and integration contract.

## Documentation

The [documentation index](docs/README.md) is the catalogue for architecture, development, integration, and operations material. The most useful entry points are:

- [Target architecture](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure](docs/architecture/repository-structure.md)
- [Developer guide](docs/development/DEVELOPER-GUIDE.md)
- [Coding standards](docs/development/CODING-STANDARDS.md)
- [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md)
- [ERP implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)
- [Environment variables and secrets](docs/operations/environment-variables.md)

## Contributing

Before changing the repository, read [AGENTS.md](AGENTS.md), the relevant accepted ADR, the applicable roadmap slice, and the affected domain documentation. Keep changes scoped, preserve the Alembic migration history, update API contracts and tests with behavior changes, and verify the exact final commit.

Repository-specific contribution rules, approval requirements, production-operation restrictions, and required checks belong in `AGENTS.md` and the Engineering Playbook. This README does not override them.

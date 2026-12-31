# ARIMA ERP Operations Platform

ARIMA is an enterprise resource planning platform being developed to connect procurement, inventory, sales, fulfillment, point of sale (POS) and financial operations. The current delivery objective is MVP **v0.2.0**.

This page is the short orientation and entry point. Detailed user instructions, engineering rules, operational procedures and delivery status each have a separate source of truth.

## Choose your path

| If you are... | Start here |
| --- | --- |
| An end user or evaluator | [ARIMA user guide](docs/software/user/USER-GUIDE.md) |
| Evaluating the browser experience | [Browser preview guide](web/README.md) |
| Setting up or changing the code | [Developer guide](docs/agents/DEVELOPER-GUIDE.md) and [AGENTS.md](AGENTS.md) |
| Reviewing architecture or integration boundaries | [Documentation index](docs/README.md) and accepted [architecture decisions](docs/README.md#architecture-and-technical-decisions) |
| Operating an environment | [Operations documentation](docs/README.md#operations-and-support) |
| Tracking delivery and future goals | [ERP implementation roadmap](docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md) |

## Product scope

The v0.2.0 target brings together these business capabilities:

- **Procurement:** suppliers, purchase orders, approvals, goods receipts, returns and invoice matching.
- **Inventory:** stock movements, reservations, transfers, adjustments and reconciliation.
- **Sales and fulfillment:** customers, sales orders, shipments and returns.
- **POS and payments:** sessions, tenders, cash movements, settlement and reconciliation.
- **Finance and treasury:** invoices, receipts, supplier payments, journal posting, bank reconciliation and reporting.
- **Platform controls:** tenant isolation, role-based access, audit history, idempotency, API contracts and durable integration events.

These are product objectives, not a claim that every workflow is implemented or qualified. The roadmap records actual progress and release evidence. Capabilities outside the MVP require an agreed requirement and architecture decision before entering scope.

## Current experience and limitations

The repository includes a dependency-free browser preview served by the Rust API at `/app/`. Selected Procurement, Sales & Fulfillment and Finance workflows are connected to the API. Some dashboard values and other screens remain illustrative fixtures.

The preview currently uses a user-supplied OIDC access token held in page memory; it does not yet provide a production-grade login and session lifecycle. Use only an approved test environment and test data. A successful readiness check confirms API/database availability, not authentication or business-workflow qualification.

Read the [user guide](docs/software/user/USER-GUIDE.md) before evaluating the preview. It explains safe access, supported behavior, limitations and support boundaries.

## Architecture at a glance

| Area | Responsibility |
| --- | --- |
| Rust Core | `rust-api/` contains the Axum/Tokio/SQLx modular-monolith target: four logical layers and fourteen business modules (ADR-018) mapped in the [module ownership map](docs/software/architecture/module-ownership.md), deployed as one Rust Core container. |
| Compatibility runtime | `app/` contains the Python/FastAPI compatibility implementation. The root `Dockerfile` still builds this runtime; the Rust API has a separate `rust-api/Dockerfile`. Runtime migration is governed by roadmap cutover gates. |
| Business data | PostgreSQL is authoritative for business, financial, tenant, audit and durable integration state. |
| Application schema | `migrations/` is the Alembic application-schema history. SQLx is the Rust data-access layer, not a second migration system. |
| Identity and authorization | OIDC/JWKS identity validation combines with server-side identity, membership and permission records, tenant-scoped transactions and PostgreSQL RLS. |
| Browser client | `web/` is a vanilla HTML/CSS/JavaScript preview embedded in the Rust API for local development and packaged as a separate nginx container (`web/Dockerfile`, ADR-017) that proxies same-origin API paths; it is not a React/Vite production frontend. |
| Background delivery | A separate Rust outbox-worker container delivers PostgreSQL outbox events at least once; receivers must deduplicate using stable event identity. |
| PostgreSQL | PostgreSQL runs as a separate container; the four-container target is Rust Core, PostgreSQL, outbox worker and frontend. |
| Optional cache | Redis is optional, cache/coordination-only and non-authoritative; see [Redis cache and streams policy](docs/software/operations/redis-best-practices.md). It must not own financial or inventory truth, idempotency or durable outbox delivery. |

Keep the modular-monolith boundary. New services, brokers, mandatory infrastructure dependencies, frontend build systems or alternative schema-migration systems require demonstrated need and an accepted architecture decision. The separate static frontend container is approved by [ADR-017](docs/software/architecture/adr/ADR-017-separate-frontend-container.md); the fourteen-module layered architecture and four-container topology are recorded in [ADR-018](docs/software/architecture/adr/ADR-018-fourteen-module-layered-architecture.md). See the [business logic architecture](docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md) and [target architecture](docs/software/architecture/ARIMA-TARGET-ARCHITECTURE.md).

## Developer quickstart

### Prerequisites

- Git
- Docker Engine with Docker Compose v2, or Podman with a Compose provider (`podman compose` or `podman-compose`)
- Rust toolchain pinned in `rust-toolchain.toml`, including `rustfmt` and `clippy`
- Python version pinned in `.python-version` for compatibility tests and migration tooling
- VS Code Dev Containers or GitHub Codespaces (optional)

### Start the local stack

From the repository root, with Docker Compose available:

```bash
bash scripts/arima-rust.sh up
```

The helper prepares the local Compose workspace and PostgreSQL database, provisions separate local database roles, applies the Alembic migration history, performs configured checks, builds the Rust API and starts two API instances behind Nginx.

Open the preview at [http://localhost:8080/app/](http://localhost:8080/app/). Nginx readiness is available at [http://localhost:8080/health/ready](http://localhost:8080/health/ready); the direct API port is 8000.

Stop the API and Nginx services while preserving the local PostgreSQL volume:

```bash
bash scripts/arima-rust.sh down
```

For setup details, build/test commands and prerequisites, use the [developer guide](docs/agents/DEVELOPER-GUIDE.md) and [AGENTS.md](AGENTS.md). Local credentials are created in the ignored `.devcontainer/.env`; never commit that file or replace credentials for an existing database volume.

## Configuration and security

The complete environment-variable inventory and secret-handling contract live in [environment variables and secrets](docs/software/operations/environment-variables.md). Do not duplicate the variable inventory here.

Keep credentials in approved secret stores or ignored local development files. Never commit secrets, local credential files, database dumps, tokens or production configuration. API and outbox worker processes must use dedicated least-privilege database identities; migration credentials must not be exposed to runtime processes.

## Development and verification

Use the committed `rust-api/Cargo.lock` and `--locked` for Cargo build, test and qualification commands. Canonical commands and prerequisites are maintained in [AGENTS.md](AGENTS.md) and the [developer guide](docs/agents/DEVELOPER-GUIDE.md).

A check proves only the behavior it actually executes:

- A test skipped because a database or other prerequisite is absent is not a passing integration test.
- Route-to-OpenAPI path coverage does not prove complete request/response schema conformance.
- A successful build, health check, migration or deployment does not by itself qualify an ERP business lifecycle.
- Qualification evidence must apply to the exact commit being reviewed; an earlier green run does not qualify a later commit.

Follow the [Engineering Playbook](docs/agents/ENGINEERING-PLAYBOOK.md) for change, review and verification discipline.

## Product direction and release goals

The future target is a secure, tenant-isolated ERP platform with qualified end-to-end business workflows, auditable financial and inventory state, recoverable integrations, reliable operations and controlled production releases.

The MVP sequence is dependency-driven: platform and CI qualification; security and database controls; procurement and inventory; sales and fulfillment; POS and finance; integration and recovery; staging and release evidence; then a separately approved production cutover.

The [ERP implementation roadmap](docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md) is the single source for current status, blockers, priorities, acceptance criteria and release gates. Do not infer completion from this summary or from source-code presence.

## Documentation and contribution

The [documentation index](docs/README.md) organizes guidance by audience and responsibility:

- End-user guidance describes observable behavior and safe usage.
- Development guidance owns setup, commands, code standards and contribution workflow.
- Architecture decisions own accepted technical boundaries.
- Operations guidance owns environment, deployment, recovery and support procedures.
- The roadmap owns implementation status and future delivery sequencing.

Before changing the repository, read [AGENTS.md](AGENTS.md), the relevant accepted ADR, the applicable roadmap slice and affected domain documentation. Keep changes scoped, preserve the Alembic migration history, update API contracts and tests with behavior changes, and verify the exact final commit.

This README is an entry point, not a second implementation-status register or substitute for detailed instructions.

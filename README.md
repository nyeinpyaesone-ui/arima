# ARIMA Operations Platform

ARIMA is an enterprise operations and ERP platform being developed as a **Rust modular monolith** with PostgreSQL as its authoritative data store. The v0.1.0 MVP focuses on dependable procurement, inventory, sales, POS, payment and finance workflows, with tenant isolation, auditable transactions and controlled release gates.

> **Project status:** active migration and qualification. Rust is the canonical backend target, but the migration is not complete and production has not been cut over. The existing Python/FastAPI application remains a compatibility and behavioral-parity reference; the root production `Dockerfile` and live Railway production runtime remain on the existing Python runtime until the documented gates pass.

Start with the [documentation index](docs/README.md), then review [AGENTS.md](AGENTS.md) before making repository changes.

## Product and MVP scope

The platform is organized as bounded business domains within one deployable application.

| v0.1.0 priority | Scope |
| --- | --- |
| Procurement | Suppliers, purchase orders, approvals, goods receiving and source-linked returns |
| Inventory | Stock movements, reservations, transfers, adjustments and reconciliation |
| Sales | Customers, sales orders, fulfillment and source-linked returns |
| POS and payments | Sessions, tenders, settlement controls, closing and recovery |
| Finance | Invoices, receipts, supplier payments, journals and reconciliation |
| Platform | Tenant identity, RBAC, PostgreSQL RLS, audit, idempotency and transactional outbox |

HCM/payroll, manufacturing/MRP, broad CRM, advanced forecasting and autonomous AI execution are outside the v0.1.0 delivery boundary unless separately approved. The optional AI planner is proposal-only: it may use explicitly permitted read-only tools, and its proposals are not executed business transactions.

Implementation presence is not release qualification. Several workflow and cross-domain gates remain open, including provider settlement/recovery, accounting policy edges, branch/UOM enforcement, end-to-end PostgreSQL qualification, receiver-side outbox deduplication and staging recovery. See the [implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md) for the authoritative status and exit criteria.

## Architecture

- **Backend:** Rust (edition 2024), Axum, Tokio, SQLx, Serde and structured tracing.
- **Application shape:** modular monolith; do not introduce microservices or a message broker without an accepted architecture decision.
- **Database:** PostgreSQL is the source of truth for business, inventory and financial state.
- **Migrations:** the existing Alembic lineage in `migrations/` remains authoritative during the migration. Do not rewrite or reorder applied revisions.
- **Identity:** OIDC/JWKS-backed identity with tenant resolution and database-enforced authorization boundaries.
- **Browser workspace:** dependency-free HTML, CSS and JavaScript in `web/`, embedded in the Rust binary and served at `/app/`.
- **Compatibility reference:** `app/` retains the Python/FastAPI implementation for parity checks until explicit cutover approval.
- **Integration delivery:** a separate PostgreSQL transactional outbox and least-privilege Rust worker; Redis is not a source of truth and is not required for durable delivery.

The accepted Rust migration decision is documented in [ADR-008](docs/architecture/adr/ADR-008-rust-backend-migration.md). See the [target architecture](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md) and [repository structure](docs/architecture/repository-structure.md) for boundaries and ownership.

## Repository layout

```text
rust-api/       Canonical Rust API crate and outbox-worker binary
app/            Python/FastAPI compatibility and parity reference
web/            Dependency-free browser workspace embedded by the Rust API
api/            OpenAPI contract (api/openapi.yaml)
migrations/     Authoritative Alembic schema migration lineage
supabase/       Supabase CLI configuration, auth/RLS migrations and tests
integrations/   External client integrations (including the PHP HTTP client)
k8s/            Inert Kubernetes staging templates and manifests
scripts/        Development bootstrap, database helpers and qualification scripts
tests/          Python parity test suite
docs/           Architecture decisions, engineering guidance, contracts and runbooks
.github/        CI, qualification, image publishing and release workflows
```

## Quick start

### Prerequisites

- Git
- Docker Engine with Docker Compose v2
- A supported Dev Container environment
- Network access to fetch pinned development dependencies

The local bootstrap uses PostgreSQL 17 and creates ignored, local-only credentials. It does not configure hosted credentials or authorize changes to remote environments.

### Initialize the development workspace

From the repository root:

```bash
# Generate local-only environment credentials on the host.
bash scripts/dev-env-setup.sh --generate-env-only
```

Then open or reopen the repository in its Dev Container. The configured post-create command runs:

```bash
bash scripts/dev-env-setup.sh --in-container
```

For the host-based Docker/Podman Compose setup, run:

```bash
bash scripts/dev-env-setup.sh
```

The bootstrap provisions separate local administrator, runtime, migration and outbox-worker database roles, applies the existing Alembic lineage and least-privilege grants, and runs the configured qualification checks. Preserve the local credential file alongside its PostgreSQL volume; do not delete the volume as a routine reset. See the [developer guide](docs/development/DEVELOPER-GUIDE.md) and [environment and secret contract](docs/operations/environment-variables.md).

### Run the Rust API

With a qualified local PostgreSQL database and runtime connection configured:

```bash
PORT=10000 RUST_DATABASE_URL="$RUST_DATABASE_URL" \
  cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

Open the browser workspace at:

```text
http://localhost:10000/app/
```

The browser preview is a mixed implementation: selected Procurement, Sales & Fulfillment and Finance screens call authenticated Rust API workflows, while dashboard metrics and remaining screens still use demonstration fixtures. A healthy readiness response confirms API/database connectivity only; it does not prove user authentication or business-domain qualification. See [web/README.md](web/README.md).

## Validation

Run commands from the repository root. Cargo commands use the committed lockfile and `--locked`.

```bash
# Formatting
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check

# Linting
cargo clippy --manifest-path rust-api/Cargo.toml --locked \
  --all-targets --all-features -- -D warnings

# Rust tests
cargo test --manifest-path rust-api/Cargo.toml --locked \
  --all-targets --all-features

# Release builds
cargo build --manifest-path rust-api/Cargo.toml --locked \
  --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked \
  --release --bin outbox-worker

# API contract route coverage
bash scripts/qualification/check-openapi-coverage.sh

# Full Rust/PostgreSQL qualification (requires configured local DB and tools)
bash scripts/qualification/run-rust-qualification.sh

# Python compatibility/parity suite (use the bootstrapped virtual environment)
.venv/bin/pytest
```

A green test command is meaningful only for the checks it actually executed. Database-backed tests may require explicit environment variables; some integration tests skip when their prerequisites are absent. A skipped test is not a pass for the behavior it was intended to cover. The OpenAPI coverage script checks registered Rust route method/path coverage; it does not validate request/response schema parity or prove that every OpenAPI operation has a Rust handler.

CI and qualification evidence must be checked against the exact commit SHA being reviewed. Queued, skipped, startup-failed, incomplete or stale-head workflow runs are not passing evidence. Read [AGENTS.md](AGENTS.md) for the repository's exact commands, environment requirements and workflow rules.

## Security and data integrity

These are architectural requirements; verify the implementation and effective runtime configuration before claiming a deployment is compliant.

- PostgreSQL is authoritative for tenant, inventory and financial state.
- API and worker database roles must be dedicated, non-superuser, non-owner and `NOBYPASSRLS`; migration ownership is separate.
- Apply tenant context transaction-locally and reset it safely when pooled connections are returned.
- Derive tenant identity from a verified OIDC claim and trusted membership mapping. Never trust a client-supplied tenant ID, role, approval state or payment status.
- Enforce RBAC, row-level security, audit events and idempotency at the server/database boundary.
- Keep posted journals, stock movements and audit records immutable; use explicit compensating transactions for corrections.
- Keep financial writes, audit records and idempotency completion within the same database transaction.
- Treat external model output as untrusted. AI proposals remain pending review and cannot directly post journals, move stock, approve payments or execute business writes.
- Keep credentials out of Git, browser assets, container build arguments and logs. Use approved secret storage for hosted environments.

See [environment and secret contract](docs/operations/environment-variables.md), [API contract](docs/integration/API-CONTRACT.md) and [coding standards](docs/development/CODING-STANDARDS.md).

## Deployment and release boundaries

Kubernetes is approved for **staging qualification only**, using immutable image digests and an explicitly gated staging workflow. The checked-in Kubernetes templates are not production deployment authorization.

The existing Python production runtime remains in place until Rust parity, security review, staging qualification, backup/restore and rollback evidence, operational readiness and independent domain/accounting approval are complete. Production cutover requires separate explicit approval. Do not infer permission to migrate a hosted database, activate a remote Auth hook, change production secrets, deploy or switch runtime from a passing local test or an architecture decision alone.

- [Kubernetes staging plan](docs/operations/KUBERNETES-STAGING-PLAN.md)
- [Outbox worker operations](docs/operations/outbox-worker.md)
- [ERP implementation roadmap and release gates](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)

## Documentation

| Document | Purpose |
| --- | --- |
| [Documentation index](docs/README.md) | Complete repository documentation map |
| [Engineering playbook](docs/development/ENGINEERING-PLAYBOOK.md) | Engineering workflow, review and release practices |
| [Developer guide](docs/development/DEVELOPER-GUIDE.md) | Local setup and development workflow |
| [Target architecture](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md) | System boundaries and cutover gates |
| [Repository structure](docs/architecture/repository-structure.md) | Directory ownership and module boundaries |
| [ERP domain requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md) | Functional and non-functional requirements |
| [Implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md) | Phase status, blockers and acceptance criteria |
| [Environment variables](docs/operations/environment-variables.md) | Runtime configuration and secret handling |

## Contribution rules

1. Read `AGENTS.md`, the relevant ADR and the affected domain documentation before changing code.
2. Keep changes scoped to the existing branch/PR and preserve unrelated work.
3. Preserve migration history, API compatibility, tenant isolation and financial/inventory invariants.
4. Add or update tests for success, denial, cross-tenant access, retries, concurrency and rollback as applicable.
5. Run the relevant checks and record exact commands, results and tested commit SHA.
6. Obtain independent review for security-sensitive, financial and release-critical changes.
7. Do not claim production readiness or cutover until every applicable roadmap gate has evidence and explicit approval.

For detailed engineering policy, see [AGENTS.md](AGENTS.md) and the [Engineering Playbook](docs/development/ENGINEERING-PLAYBOOK.md).

# ARIMA Operations Platform

ARIMA is an enterprise resource planning (ERP) platform under active development. Its current MVP work focuses on the operational and financial workflows that connect procurement, inventory, sales, fulfillment, point of sale (POS), payments, and accounting.

The repository is migrating from a Python/FastAPI implementation to a **Rust/Axum modular monolith**. PostgreSQL remains the authoritative store for business, financial, audit, and tenant data throughout that transition.

> **Project status:** v0.1.0 is an implementation target, not a declaration of production readiness. The Rust backend and browser preview contain meaningful workflow slices, but full domain parity, security qualification, end-to-end recovery, and production cutover gates remain open. The live production container remains on the Python compatibility runtime.

## Product scope

### v0.1.0 delivery focus

- **Procurement:** suppliers, purchase orders, approvals, goods receipts, supplier returns, and supplier invoice matching.
- **Inventory:** stock movements, reservations, transfers, adjustments, and reconciliation visibility.
- **Sales and fulfillment:** customers, sales orders, shipments, and sales returns.
- **POS and payments:** session/tender lifecycle, settlement verification, and close controls.
- **Finance:** invoices, receipts, payments, journal posting, treasury, and reconciliation foundations.
- **Platform controls:** tenant isolation, role-based authorization, audit history, idempotency, API contracts, and durable integration events.

The source contains implementation slices across these areas; the presence of a route or screen does not mean the complete business lifecycle has passed qualification.

### Deferred scope

HCM/payroll, manufacturing/MRP, full CRM, advanced forecasting, broad autonomous AI workflows, multi-region operation, and a microservices split are outside the current v0.1.0 delivery focus unless separately approved.

## Architecture

| Concern | Current direction |
| --- | --- |
| Backend target | Rust (edition 2024), Axum, Tokio, SQLx |
| Application shape | Modular monolith; domain modules remain in one deployable API |
| Primary database | PostgreSQL |
| Schema migrations | Existing Alembic lineage remains authoritative during the Rust migration |
| Identity | OIDC/JWKS verification, with Supabase as the intended identity provider |
| Authorization | Tenant-aware RBAC, transaction-scoped tenant context, and PostgreSQL row-level security (RLS) |
| Browser experience | Dependency-free HTML, CSS, and JavaScript in `web/`, embedded in the Rust API at `/app/` |
| Compatibility reference | Python 3.12 / FastAPI in `app/`, retained for behavioral parity until cutover |
| Background delivery | PostgreSQL transactional outbox and a separate Rust outbox-worker binary |
| API contract | OpenAPI document at `api/openapi.yaml` |

### Important migration boundary

Rust is the canonical backend target, but the migration is not complete:

- The root `Dockerfile` still builds the Python/FastAPI production runtime.
- The Python implementation remains a compatibility and behavioral-parity reference; do not remove it before the approved cutover gates pass.
- The embedded browser preview is not yet a complete production frontend. It contains connected procurement, sales/fulfillment, and finance workflows alongside illustrative dashboard and other demo fixtures.
- The local Supabase tenant-claim hook is disabled pending the required trusted membership provisioning and reconciliation workflow. CI tests do not activate a hosted hook or provision hosted users.
- Kubernetes manifests and deployment plans are not evidence of a production Kubernetes deployment.

Do not switch the production entrypoint, apply hosted migrations, activate remote Auth hooks, change production secrets, or cut over a live service as part of ordinary feature work.

## Security and data integrity

The following are architectural requirements, not optional application conventions:

1. **PostgreSQL is authoritative.** Redis, if introduced, is disposable cache/coordination only and must never become financial truth.
2. **Separate database roles.** API runtime, migration owner, and outbox worker use distinct credentials and privileges. The API runtime must be non-superuser, must not own protected tables, and must not have `BYPASSRLS`.
3. **Enforce tenant isolation in the database.** Resolve tenant identity from trusted authentication and membership data. Set tenant context transaction-locally and prevent pooled-connection context leakage.
4. **Keep sensitive mutations atomic.** Business changes, audit events, idempotency state, and related outbox records should commit in the same transaction when they represent one business action.
5. **Preserve financial and inventory history.** Posted journals, settlements, stock movements, and audit records are immutable; corrections use explicit reversal or adjustment records.
6. **Fail closed.** Authentication, authorization, tenant resolution, and payment/settlement verification must reject missing, invalid, or untrusted evidence.
7. **Constrain AI integrations.** The optional AI coordinator is proposal-oriented and permission-bounded. Model output is not authorization and must not directly post journals, payments, or stock movements.
8. **Keep secrets out of Git.** Use local ignored environment files for development and approved secret stores for hosted environments.

## Repository map

```text
.
├── rust-api/                 Rust/Axum API crate and outbox-worker binary
├── app/                      Python/FastAPI compatibility implementation
├── web/                      Embedded browser preview (HTML/CSS/JavaScript)
├── api/                      OpenAPI contract
├── migrations/               Authoritative Alembic schema history
├── supabase/                 Supabase CLI config, Auth/RLS migrations and tests
├── integrations/             External client integrations (including PHP client)
├── tests/                    Python parity and integration tests
├── scripts/
│   ├── db/                   Database role and privilege helpers
│   └── qualification/        API, PostgreSQL, migration and recovery checks
├── .devcontainer/             Development container and Compose configuration
├── .github/workflows/        CI and gated delivery workflows
└── docs/
    ├── architecture/         Architecture blueprint, repository map and ADRs
    ├── development/          Developer guide, coding standards and playbook
    ├── integration/          API and ERP domain contracts
    ├── operations/            Roadmap, environment contract and runbooks
    └── runbooks/              Operational procedures
```

## Getting started

### Prerequisites

- Git
- Docker Engine with the Compose v2 plugin (for the supported local database/Dev Container workflow)
- Rust toolchain specified by `rust-toolchain.toml` (including `rustfmt` and `clippy`)
- Python version specified by `.python-version` for compatibility tests and migration tooling
- A supported development environment such as VS Code Dev Containers or GitHub Codespaces

### Recommended: Dev Container

Clone the repository and prepare a local-only environment file:

```bash
bash scripts/dev-env-setup.sh --generate-env-only
```

Then open or reopen the repository in its Dev Container. The configured `postCreateCommand` runs:

```bash
bash scripts/dev-env-setup.sh --in-container
```

For a host-based Docker/Podman Compose setup, run:

```bash
bash scripts/dev-env-setup.sh
```

The bootstrap provisions the local PostgreSQL development roles, applies the existing Alembic migration lineage, and runs the configured qualification steps. It stores generated local credentials in the ignored `.devcontainer/.env`; do not commit that file. The outbox worker is an opt-in Compose profile, not part of the default workspace.

### Run the Rust API

After the local database is prepared and the Rust API environment is configured:

```bash
cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

The API binds to `PORT` (default `10000`). Open the browser preview at:

```text
http://localhost:10000/app/
```

The API requires `RUST_DATABASE_URL` or `DATABASE_URL`. OIDC configuration is environment-driven; the API may start without OIDC configured, but protected requests fail closed.

For the Compose/Nginx development topology, use the helper documented in `AGENTS.md` and the developer guide; the preview is available through the forwarded Nginx port.

## Configuration

Do not copy real credentials into documentation, source files, tests, or issue comments. The complete variable catalog and worker contract are maintained in [Environment variables and secrets](docs/operations/environment-variables.md).

| Variable | Purpose |
| --- | --- |
| `RUST_DATABASE_URL` or `DATABASE_URL` | Rust API database connection |
| `MIGRATION_DATABASE_URL` | Alembic migration-owner connection |
| `ARIMA_OUTBOX_DATABASE_URL` | Separate outbox-worker database connection |
| `ARIMA_DB_ADMIN_URL` | Disposable/local database setup and qualification tests |
| `SUPABASE_URL` or `ARIMA_OIDC_ISSUER` | OIDC issuer configuration |
| `SUPABASE_JWKS_URL` | Optional explicit JWKS endpoint |
| `ARIMA_OIDC_AUDIENCE` | Expected token audience (default: `authenticated`) |
| `ARIMA_OIDC_TENANT_CLAIM` | Trusted tenant claim (default: `tenant_id`) |
| `PORT` | HTTP bind port (default: `10000`) |

The outbox worker also requires its configured HTTPS destination and signing secret. See [Outbox worker operations](docs/operations/outbox-worker.md) for its complete contract and safety constraints.

## Development checks

Run commands from the repository root. Use the checked-in lockfile and `--locked` for Cargo operations.

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

# Python compatibility/parity suite (after installing the repository's dev dependencies)
pytest

# API contract coverage and database-backed qualification
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh
```

Some tests require database environment variables and intentionally cannot prove database behavior when run without them. In particular, a green unit-only test run is not evidence of PostgreSQL RLS, tenant isolation, migration, outbox recovery, or end-to-end workflow qualification. Check the test output and CI job coverage rather than treating skipped tests as passes.

## API and browser integration

- API business resources use the `/api/v1` prefix.
- The OpenAPI contract is maintained in [api/openapi.yaml](api/openapi.yaml).
- The embedded browser preview is served from the Rust API at `/app/` and does not require a separate Node build.
- The preview's connected procurement, sales/fulfillment, and finance screens use an in-memory OIDC access token supplied by the user. The preview does not provide a complete production login/session experience.
- Dashboard figures and screens not connected to qualified API workflows may still use demonstration fixtures.
- OpenAPI route-coverage checks currently verify registered Rust route method/path coverage. They do not by themselves prove complete request/response schema parity or that every documented operation has a corresponding implementation.

See the [API contract](docs/integration/API-CONTRACT.md), [browser preview guide](web/README.md), and [ERP domain requirements](docs/integration/ERP-DOMAIN-REQUIREMENTS.md).

## Delivery and production readiness

The delivery model is development → CI qualification → isolated staging → separately approved production release.

A successful CI run on one commit does not qualify a later commit. Verify the exact commit SHA and the required workflow jobs for every proposed merge or release. Production cutover requires, at minimum:

- Contract-by-contract Rust/Python behavioral parity for the required v0.1.0 scope.
- PostgreSQL integration, RLS-negative, tenant-isolation, idempotency, concurrency, and recovery tests.
- Independent security, ERP-domain, and accounting review.
- Qualified finance, inventory, procurement, POS, fulfillment, and settlement invariants.
- Outbox receiver deduplication, replay, crash/restart, and operator recovery evidence.
- Production-relevant logs, metrics, alerting, backup/restore and migration-recovery evidence.
- A reviewed immutable Rust artifact, isolated staging acceptance, rollback plan, and explicit release approval.

Until those gates are accepted, the Python production runtime and existing migration history must remain intact. A staging manifest, source implementation, skipped test, or successful health check alone is not production approval.

## Documentation

- [Documentation index](docs/README.md)
- [Target architecture and cutover gates](docs/architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure and ownership](docs/architecture/repository-structure.md)
- [ADR-008: Rust backend migration](docs/architecture/adr/ADR-008-rust-backend-migration.md)
- [ADR-009: ERP domain modules](docs/architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010: API contracts and integrations](docs/architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [ADR-011: Kubernetes staging platform](docs/architecture/adr/ADR-011-kubernetes-staging-platform.md)
- [ERP implementation roadmap](docs/operations/ERP-IMPLEMENTATION-ROADMAP.md)
- [Developer guide](docs/development/DEVELOPER-GUIDE.md)
- [Coding standards](docs/development/CODING-STANDARDS.md)
- [Engineering playbook](docs/development/ENGINEERING-PLAYBOOK.md)
- [Environment variables and secrets](docs/operations/environment-variables.md)

For repository-specific agent instructions and exact command caveats, read [AGENTS.md](AGENTS.md) before making code or infrastructure changes.

## Contribution principles

- Keep the modular monolith; introduce new infrastructure or service boundaries only through an accepted architecture decision.
- Preserve the existing Alembic migration history. Never rewrite, rename, or reorder an applied revision.
- Make sensitive business changes tenant-scoped, authorized, idempotent, audited, and transactional.
- Add or update OpenAPI contracts and tests with every API change.
- Keep local credentials, production secrets, generated artifacts, and database dumps out of Git.
- Run relevant checks and inspect the exact diff before committing.
- Do not merge, deploy, apply hosted migrations, or change production configuration without the required approvals and release gates.

---

**ARIMA v0.1.0 is an actively developed ERP foundation.** Use the roadmap and exact-head CI evidence to distinguish implemented code from qualified and production-ready capabilities.

# Repository structure and module boundaries

## Current repository shape

```text
.
├── .devcontainer/                 # reproducible Codespaces/VS Code environment
├── .github/
│   ├── actions/                   # pinned reusable setup actions
│   └── workflows/                 # CI and opt-in tooling workflows
├── app/                           # Python/FastAPI parity reference (temporary)
├── docs/
│   ├── architecture/adr/          # accepted architecture decisions
│   ├── development/               # contributor standards and guide
│   ├── integration/               # API, identity, event and external contracts
│   └── operations/                # rollout, recovery and qualification plans
├── migrations/                    # single authoritative Alembic lineage
├── rust-api/
│   ├── src/                       # canonical Rust/Axum application
│   └── Cargo.toml
├── scripts/
│   ├── db/                        # least-privilege role/bootstrap SQL
│   └── qualification/             # recovery and operational qualification
├── supabase/                      # identity hook configuration and tests
├── tests/                         # Python parity and PostgreSQL integration tests
├── Dockerfile                     # current Python parity runtime; do not cut over early
└── render.yaml                    # declarative deployment target; not a live-service mutation
```

The repository currently has no checked-in frontend application. Do not invent frontend build pipelines, environment variables, or deployable frontend services until a frontend source tree is approved and added.

## Target Rust modular-monolith shape

As domain slices are implemented, organize Rust code by bounded context rather than creating one service per business capability:

```text
rust-api/src/
├── main.rs                        # process composition and shared state
├── platform/                      # auth, tenant context, permissions, audit, idempotency
├── shared/                        # money, pagination, errors, time, identifiers
├── finance/                       # GL, AP, AR, cash, assets, budgets
├── people/                        # employee, payroll, attendance, performance, recruiting
├── supply_chain/                  # procurement, order, inventory, warehouse, logistics
├── manufacturing/                 # BOM, planning, work orders, quality, costing, maintenance
├── customer/                      # CRM, pipeline, campaigns, service, quotes, analytics
├── integrations/                  # webhooks, outbox, MCP adapters, external providers
└── observability/                 # health, metrics, tracing
```

This is the intended destination, not a claim that those directories or modules already exist. Move current `auth.rs`, `domain.rs`, `finance.rs`, and `inventory.rs` into the corresponding module layout only in a dedicated refactor that preserves public routes and exact behavior.

## Boundary rules

- PostgreSQL is the authoritative store. A domain owns its tables and invariants; cross-domain writes use an explicit application service and one transaction where atomicity is required.
- Modules communicate through typed Rust interfaces/application services. Do not make modules call one another's HTTP endpoints internally.
- Shared platform code owns authentication, tenant isolation, RBAC, audit, idempotency, outbox delivery, and common error semantics.
- Domain code owns its business rules and repositories. Avoid a generic repository abstraction that hides SQL constraints or transaction boundaries.
- Keep one deployable application until measured throughput, isolation, team ownership, or fault-containment requirements justify a service split in a new ADR.
- Every tenant-owned business table must have tenant scoping, forced RLS, least-privilege grants, appropriate indexes, audit policy, and migration/rollback strategy.
- Preserve the single Alembic migration lineage while Python remains the migration runner. Do not add a competing SQLx migration history.

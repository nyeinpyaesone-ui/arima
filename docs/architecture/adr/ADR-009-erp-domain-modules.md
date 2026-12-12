# ADR-009: ERP bounded contexts in a modular monolith

- Status: Accepted for v0.1.0 on 2026-12-07; no service split authorized
- Note: Accepted as the target architecture. Domain slices remain partial; the React SPA is deferred and the static `web/` preview is demo-only.
- Date: 2026-12-02
- Related: ADR-008 (Rust backend migration)

## Context

The product scope now includes Finance & Accounting, Human Capital Management, Supply Chain Management, Manufacturing/MRP, and Customer Relationship Management. These domains share tenant identity, authorization, audit, transaction, reporting, and integration requirements. Deploying them as independent microservices before their contracts and operational boundaries are stable would add distributed transaction and deployment complexity without demonstrated benefit.

## Decision

Implement the ERP as a Rust/Axum modular monolith backed by PostgreSQL. Use bounded contexts with explicit application-service interfaces and domain-owned data. Keep the existing Python/FastAPI implementation as a parity reference only; ADR-008 keeps Rust as the canonical target. FastAPI-specific conventions in the requirements are satisfied by preserving documented REST semantics and OpenAPI contracts, not by making Python the target runtime.

Bounded contexts:

1. Finance: general ledger, payables, receivables, cash, fixed assets, budgets.
2. People: employee directory, payroll, time/attendance, performance, recruitment, learning.
3. Supply chain: procurement, sales/order management, inventory, warehouse, logistics, demand planning.
4. Manufacturing: BOM/routings, production planning, work orders, quality, costing, maintenance.
5. Customer: contacts, pipeline, campaigns, service, quotes/proposals, customer analytics.
6. Platform: tenants, identity, RBAC, audit, idempotency, approvals, outbox, reporting primitives and integration adapters.

## Data ownership and consistency

- PostgreSQL owns all authoritative business and financial records. Redis may be introduced for cache/coordination only; it is never the ledger or source of truth.
- A business operation that changes multiple records in one bounded context must use one ACID transaction.
- Cross-domain operations must define their consistency boundary explicitly. Use an outbox for reliable asynchronous propagation; do not claim a distributed ACID transaction.
- Journal posting, payroll finalization, stock movement, order fulfillment, and production completion are controlled state transitions. Posted/finalized records are corrected by explicit reversal/adjustment records, not destructive edits.
- Every mutation is tenant-scoped, permission-checked, idempotent where retryable, and audited in the same transaction.
- Use integer minor units or exact PostgreSQL NUMERIC/decimal representations for money and quantities; never use binary floating-point for authoritative amounts.
- Tenant context must be transaction-scoped and enforced by PostgreSQL RLS. Runtime roles remain non-superuser and NOBYPASSRLS.

## API and integration

Expose versioned REST resources under `/api/v1`, describe supported operations in OpenAPI 3.1, and retain stable error, pagination, idempotency, and authorization conventions. Webhooks are asynchronous notifications delivered from a transactional outbox. MCP adapters are integration surfaces over existing application services; they must not bypass RBAC, approvals, idempotency, or audit.

## Consequences

- Modules can be developed and tested independently while sharing one deployable runtime and database.
- Domain ownership and table boundaries must be documented before adding migrations.
- New domains are delivered in vertical slices: schema + constraints/RLS + application service + REST/OpenAPI + tests + operations documentation.
- Horizontal scaling initially means stateless API replicas with shared PostgreSQL, bounded connection pools, and idempotent workers. Database capacity and lock contention must be measured before scaling.
- Microservices, event sourcing, a separate message broker, and a second database are not approved by this ADR.

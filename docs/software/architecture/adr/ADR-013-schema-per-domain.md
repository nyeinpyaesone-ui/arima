# ADR-013: Keep one public PostgreSQL schema for v0.1.0

- Status: Accepted (dated deferral)
- Date: 2026-12-15
- Related: ADR-008, ADR-009, ADR-012

## Context

ARIMA has one authoritative Alembic migration lineage in `migrations/versions/` (head
`0028_ai_provenance` at the time of this decision). All business, identity, audit, idempotency,
AI and outbox tables live in the `public` schema. Tenant isolation is enforced with forced
PostgreSQL row-level security, dedicated non-owner runtime/worker roles, and catalog-driven
security verification in `scripts/db/verify-runtime-security.sql`. Introducing per-domain
PostgreSQL schemas now would require a coordinated rewrite of migrations, grants, search paths,
and every SQL string in the Rust modules without changing business behavior.

## Decision

1. Keep the single `public` schema and single Alembic lineage for v0.1.0. Never edit applied
   revisions; schema changes use new forward migrations with reviewed downgrade behavior.
2. Bounded-context ownership is logical, not a separate PostgreSQL schema. Current ownership
   (representative tables; the catalog audit in `docs/software/architecture/rls-audit.md` is the complete
   authoritative listing):

   | Bounded context | Tables owned (primary) | Notes |
   |---|---|---|
   | Tenant identity and platform | `tenants`, `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions`, `audit_events`, `idempotency_keys` | Shared platform tables; tenant-owned rows use RLS/forced RLS |
   | Accounting and finance | `accounts`, `accounting_periods`, `journal_entries`, `journal_lines`, supplier advance tables, invoice/payment/receipt headers and allocation/line tables | Posted journals and ledger rows are immutable; corrections are explicit |
   | Inventory and stock | `warehouses`, `inventory_items`, `stock_balances`, `stock_movements`, `stock_reservations`, stock transfer/adjustment tables | `stock_balances` is trigger-maintained; movements are append-only |
   | Procurement | `suppliers`, `purchase_orders`, purchase-order lines, `goods_receipts`, goods-receipt lines, procurement returns | Receipts/returns post through the inventory service |
   | Sales, fulfillment and POS | Customer/order/order-line tables, return and shipment tables, POS session/tender/shift tables | Requests use the same transaction/audit/idempotency primitives |
   | Treasury and organization | `bank_accounts`, bank statement/reconciliation tables, branches, UOM tables, treasury documents | Tenant-scoped access; no cross-tenant joins |
   | AI planning | `ai_agent_runs` | Server-assigned provenance; no direct authoritative business writes |
   | Outbox | `integration_outbox`, `integration_outbox_tenants` | Tenant registry is private to `SECURITY DEFINER` functions; worker has function-only access |

3. Shared kernel rules: every tenant-owned table must ENABLE and FORCE RLS with `USING` and
   `WITH CHECK` tenant predicates; table/sequence grants are explicit and verified after every
   migration; runtime/worker roles are non-owner, non-superuser and NOBYPASSRLS.
4. A future schema-per-domain split requires a separate accepted ADR, a migration/rollout plan
   that preserves the single lineage until cutover, equivalent RLS/grant qualification, and a
   compatibility plan for SQLx queries and operational tooling.

## Consequences

- All migrations remain in the existing lineage and continue to be checked by the catalog RLS
  audit and runtime security verification.
- Domain ownership is documented and reviewed, while PostgreSQL's schema boundary is deferred
  with an explicit re-review date no later than 2027-06-30.

# ADR-012: Keep the flat Rust module layout for v0.1.0

- Status: Accepted (dated deferral)
- Date: 2026-12-15
- Related: ADR-008, ADR-009, ADR-013

## Context

The canonical Rust backend is a single crate at `rust-api/` with flat source modules under
`rust-api/src/` and a standalone outbox worker binary in `rust-api/src/bin/outbox-worker.rs`.
The earlier architecture notes describe a future module-crate/workspace split by layer
(`api/`, `identity/`, `domains/`, `infrastructure/`, `integrations/`, `workers/`), but no such
split exists. Converting to a workspace or multiple crates now would change build/import
boundaries, increase release and Docker build surface, and distract from the ERP parity,
invariant, and staging qualification gates that remain open for v0.1.0.

## Decision

1. Keep the single `arima-api` crate and flat `rust-api/src/*.rs` layout for v0.1.0. Do not
   introduce a Cargo workspace or split modules into separate crates as part of gap remediation.
2. Logical ownership remains explicit even though the modules are flat:

   | Logical area | Current modules | Ownership rule |
   |---|---|---|
   | HTTP/composition | `main.rs`, `contract.rs`, `observability.rs`, `logging.rs` | Wiring, middleware, health/metrics and shared transport contracts only; no domain rules |
   | Identity/authorization | `auth.rs`, `domain.rs` | OIDC/JWKS verification, tenant context, RBAC, audit/idempotency primitives |
   | Shared input validation | `validation.rs` | Exact-decimal, currency, and bounded-text validators shared by handlers; no business writes |
   | Accounting/finance | `finance.rs`, `finance_ops.rs`, `finance_reports.rs`, `finance_integrity.rs`, `finance_statement_reports.rs`, `invoice_posting.rs`, `settlement.rs`, `supplier_advances.rs`, `treasury.rs` | Ledger, period, invoice posting, settlement and treasury rules |
   | Inventory/operations | `inventory.rs`, `stock_ops.rs`, `procurement.rs`, `operations.rs`, `org_inventory_setup.rs` | Stock, procurement, operational documents and setup |
   | Sales/fulfillment/POS | `commerce.rs`, `fulfillment.rs`, `pos.rs`, `pos_close.rs`, `erp_extensions.rs` | Customers, orders, shipments, returns, POS and extension records |
   | AI boundary | `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs` | Bounded planning, read-only tool and provenance; no direct business writes |
   | Async worker | `bin/outbox-worker.rs` | Leased outbox delivery only; database access through granted `arima_outbox_*` functions |

3. Cross-module database writes require an explicit domain/ADR review rather than a new shared
   helper that bypasses the owning module's transaction, permission, audit, or idempotency path.
   New Rust files should be added to the owning logical area above and registered in `main.rs`
   (for HTTP modules) only.
4. Module-boundary enforcement is currently code review plus the module-pattern audit
   (`docs/software/architecture/module-pattern-audit.md`). A custom lint or workspace split is deferred;
   if a future change needs compile-time crate isolation, it requires a new ADR with measured
   build/ownership benefits and preserved route/contract compatibility.

## Consequences

- `repository-structure.md` documents the flat layout as current and the layered tree as a
  non-binding future model.
- The outbox worker remains a second binary in the same crate; adding another deployable still
  requires an accepted ADR and operational justification.
- Revisit this deferral after the v0.1.0 Rust cutover gates pass, or when build times or module
  ownership disputes justify a crate split; the re-review date is no later than 2027-06-30.

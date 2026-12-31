# Business logic architecture — chunk mapping onto `arima`

- **Status:** Documentation-only mapping (2026-12-30). No code, migration, contract or deployment change.
- **Scope:** Maps the business-logic architecture, 14 business modules, module ownership rules and container arrangement onto the current modular monolith. Statements of alignment describe source in this checkout; statements of gaps are not claims that a capability is production-qualified.
- **Related:** `ARIMA-TARGET-ARCHITECTURE.md`, `module-pattern-audit.md`, `adr/ADR-012-rust-module-layout.md`, `repository-structure.md`.

## 1. Business logic architecture

The accepted target is a single Rust/Axum modular monolith with PostgreSQL as the authoritative system of record. ADR-012 fixes a **flat Rust module layout**: each domain module owns its `routes()`, DTOs, handlers, SQL and invariants in one `.rs` file (or one module directory), with no separate repository-trait or service layer.

| Target layer | Responsibility | Current implementation |
|---|---|---|
| Frontend | User interaction, forms, dashboards | `web/` (vanilla HTML/CSS/JS embedded via `include_str!`, served at `/app/`); illustrative preview, not a production frontend. Business calls go through `procurementRequest()`. |
| API layer | Routing, validation, request handling | `rust-api/src/main.rs` nests 24 module `.route(...)` routers under `/api/v1` and mounts service routes at top level; `validation.rs` (exact decimals, currency, bounded text), `contract.rs`, `request_context.rs`, `auth.rs`. |
| Application layer | Use cases, workflows, transactions, authorization | Thin handlers in `rust-api/src/` modules start with `domain::require_database(&state)`, validate `Idempotency-Key` via `domain::require_idempotency_key`, claim/replay via `domain::claim_idempotency_or_replay`, and orchestrate work inside `sqlx::Transaction` with permission revalidation (`domain::authorize`, `domain::begin_tenant*`), `domain::audit` and `domain::complete_idempotency` in `domain.rs`. |
| Domain layer | Business rules, entities, policies, invariants | Rules live with each module's handlers plus database constraints (`NUMERIC(20,4)` for exact amounts/quantities, tenant-scoped FKs, append-only `audit_events` trigger). IDs are `uuid::Uuid` and money/quantities are validated `String` DTOs cast to `::numeric` in SQL; there are **no typed IDs or decimal value objects** in Rust. |
| Infrastructure layer | SQLx, PostgreSQL, OIDC, outbox | SQLx `0.9` (`runtime-tokio`, `tls-rustls-ring-webpki`, `postgres`, `uuid`, `json`); OIDC/JWKS verification in `auth.rs` with bounded `reqwest` clients; outbox producer `enqueue_outbox` in `erp_extensions.rs` and separate leased worker `rust-api/src/bin/outbox-worker.rs`. |
| PostgreSQL | Persistent data, constraints, RLS | Alembic `migrations/versions/` is the single schema lineage (38 revisions, single head `0037_ap_hold_segregation`); tenant-owned tables use forced RLS and tenant-aware keys/FKs; runtime role is non-owner with `NOBYPASSRLS`. |

## 2. Business modules

| Module | Current Rust implementation | Schema / data | Status vs full module ownership |
|---|---|---|---|
| Identity | `auth.rs`, `domain.rs`, `request_context.rs` | `tenants`, `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions` | OIDC/JWKS, tenant resolution, RBAC, fail-closed `domain::authorize`. |
| Organization | `org_inventory_setup.rs` | `branches`, `branch_warehouses`, `warehouses` | Branch create + branch-to-warehouse assignment; branch-scoped authorization not wired. |
| Finance | `finance.rs`, `finance_ops.rs`, `finance_integrity.rs`, `invoice_posting.rs`, `settlement.rs`, `treasury.rs`, `budget.rs`, `collections.rs`, `credit.rs`, `ap_payment_controls.rs`, `supplier_advances.rs`, `finance_reports.rs`, `finance_statement_reports.rs` | `accounts`, `journal_entries`, `journal_lines`, `accounting_periods`, `supplier_invoices`, `supplier_payments`, `customer_receipts`, `bank_accounts`, `budgets`, `dunning_*`, `customer_promises` | GL, AP/AR posting, settlement, treasury, budget, aging/trial-balance reports; no fixed-assets or Myanmar-tax module. |
| Sales | `commerce.rs`, `fulfillment/shipment.rs`, `fulfillment/returns.rs` | `customers`, `sales_orders`, `sales_order_lines`, `sales_invoices`, `sales_invoice_lines` | Order/invoice capture, confirm, shipment and return posting; no CRM pipeline or quotes. |
| Procurement | `procurement/mod.rs`, `suppliers.rs`, `purchase_orders.rs`, `goods_receipts.rs` | `suppliers`, `purchase_orders`, `purchase_order_lines`, `goods_receipts`, `goods_receipt_lines` | Supplier/PO/goods-receipt and purchase-return paths; no EDI/ASN or supplier portal. |
| Inventory | `inventory.rs`, `stock_ops.rs` | `inventory_items`, `stock_balances`, `stock_movements`, `stock_reservations`, `stock_transfers`, `stock_adjustments`, `inventory_cycle_counts`, `units_of_measure`, `item_uom_conversions` | Items, stock movements, transfers, adjustments, cycle counts, UOM; no valuation-policy engine or demand planning. |
| Warehouse | `org_inventory_setup.rs`, `inventory.rs`, `stock_ops.rs` | `warehouses`, `branch_warehouses`, `stock_transfer_lines` | Warehouse master, branch assignment and stock transfers; no slotting, picking or wave planning. |
| POS | `pos.rs`, `pos_close.rs` | `pos_*` registers, sessions, sales, tenders, cash movements | Draft/tender capture, exact-tender checkout with stock issue, cash-count session close; external payment authorization/refunds absent. |
| Manufacturing | `erp_extensions.rs` | `bills_of_material`, `bill_of_material_lines`, `work_orders` | BOM create/activate and work-order create/release only; no work-order completion (`completed_quantity` never written), QC, maintenance or costing rollup. |
| HR | `erp_extensions.rs` | `employees`, `attendance_entries` | Employee create and attendance record only; no payroll, leave, performance, recruitment or training. |
| CRM | `commerce.rs` (`customers`), `credit.rs` | `customers` | Customer master and credit exposure only; no contacts, pipeline, campaigns, service, quotes or analytics. |
| Reporting | `finance_reports.rs`, `finance_statement_reports.rs` | Read-only aggregations over ledger/subledger tables | Receivables/payables aging (single CTE, non-correlated `GROUP BY`), trial balance with `limit`/`offset` pagination, statement reports. |
| Integrations | `erp_extensions.rs` (`enqueue_outbox`), `bin/outbox-worker.rs`, `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs` | `integration_outbox`, `integration_outbox_tenants`, `ai_agent_runs` | Worker delivers HS-JWT-signed webhooks; exactly 6 unversioned `event_type`s (HCM/MFG). No `.v1`/`.v2` topics, broker/ACLs, or wired MCP endpoint; only `procurement.search_suppliers` allowlisted. |
| Audit | `domain.rs` (`domain::audit`), `observability.rs`, `logging.rs` | `audit_events` (append-only trigger), `idempotency_keys` | Same-transaction audit records, structured JSON logs, normalized `x-request-id` correlation; no W3C traceparent/OpenTelemetry export. |

## 3. Business logic ownership

| Ownership rule | Current reality |
|---|---|
| Domain entities and business rules | Co-located in each flat `.rs` module plus PostgreSQL constraints; no per-module entity package or typed value objects. |
| Application use cases | Handler functions orchestrate `sqlx::Transaction` inside the same module; no separate service layer (ADR-012). |
| API endpoints and validation | One `routes()` per module merged once in `main.rs` (duplicate registrations clash at startup); `api/openapi.yaml` is the contract; `validation.rs` supplies shared predicates. |
| Database access and migration ownership | Module-local `sqlx::query` calls; **one shared Alembic lineage** in `migrations/versions/` (single parent per revision, tested downgrade), not per-module migration directories. |
| Authorization policies | DB-stored permission codes (e.g. `finance.*`, `inventory.*`, `procurement.*`); checked in-transaction via `domain::authorize` / `domain::authorize_principal` with transaction-local tenant context (`domain::set_tenant`, `domain::begin_tenant*`), enforced by RLS. |
| Events and integration contracts | Only `enqueue_outbox` in `erp_extensions.rs` produces domain events (6 unversioned HCM/MFG strings); the outbox worker delivers signed webhooks. Most other modules emit **no** domain events. |
| Automated tests | Rust `#[cfg(test)]` modules plus DB-backed qualification scripts under `scripts/qualification/`; no per-module test package. |

**Cross-module communication:** Today, cross-domain workflows (e.g. sales invoice → GL posting, fulfillment → stock movements, POS checkout → stock issue) call shared `domain.rs` helpers and read/write other domains' tables directly within one PostgreSQL transaction, using tenant-scoped FKs and permissions. This keeps invariants atomic but **does not yet satisfy** the target of explicit inter-module interfaces and domain events. Introducing typed event contracts (`.v1`/`.v2`) and port interfaces for new modules is a documented gap, not an existing boundary.

## 4. Container arrangement

| Component | Target deployment | Current arrangement |
|---|---|---|
| Business modules, API, domain rules, database access | Rust Core container | Single `arima-api` binary built by `rust-api/Dockerfile` from `rust-api/src/` (24 merged routers); canonical backend, but production on Railway still runs the Python compatibility runtime from the root `Dockerfile` pending roadmap cutover gates. |
| PostgreSQL | Separate container | Separate `db` service (digest-pinned Postgres in CI/dev); authoritative data, constraints and RLS. |
| Outbox processing | Separate worker process/container | Separate `outbox-worker` binary built by root `Dockerfile.outbox-worker` from `rust-api/src/bin/outbox-worker.rs`, separate `outbox-worker` service in `.devcontainer/compose.yaml`. |
| Frontend | Separate container | `web/` embedded into the Rust binary via `include_str!` and served at `/app/`; local dev adds an `nginx` reverse proxy over `app-1`/`app-2`. A separate frontend container is **not** deployed today. |

Recommendation confirmed: keep a modular monolith with domain-driven, clean module boundaries and independently testable modules; do not create one microservice or container per ERP function. The container split that exists (Rust core vs PostgreSQL vs outbox worker) is the intended boundary, with the frontend container and Python→Rust cutover remaining roadmap decisions.

## Verification

Read-only mapping against this checkout (`fe71711` + working-tree docs):
- `grep -n '\.merge(' rust-api/src/main.rs` — 24 module routers.
- `grep -n '^pub .*fn ' rust-api/src/domain.rs` — shared transaction, authorization, audit, idempotency helpers.
- `grep -rn 'enqueue_outbox' rust-api/src/` and event-type literals — 6 outbox event types in `erp_extensions.rs` only.
- `ls migrations/versions/*.py` — 38 revisions; single head `0037_ap_hold_segregation`.
- `head Dockerfile rust-api/Dockerfile Dockerfile.outbox-worker`, `.devcontainer/compose.yaml` service list — container split.

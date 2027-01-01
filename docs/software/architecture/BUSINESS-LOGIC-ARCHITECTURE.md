# Business logic architecture — fourteen modules on `arima`

- **Status:** Verified mapping refreshed 2026-12-31 against `origin/main` `2947f772`, aligned to the
  owner-approved target in [ADR-018](adr/ADR-018-fourteen-module-layered-architecture.md)
  (Approach B, staged). Documentation mapping; no code, migration, contract or deployment change.
- **Scope:** Maps the layered architecture, fourteen business modules, ownership rules and
  four-container arrangement onto the current modular monolith. Statements of alignment describe
  existing source; gaps are not claims that a capability is production-qualified.
- **Related:** [Module and ownership map](module-ownership.md) (files, tables, permissions, events,
  tests, gaps per module), [Target architecture](ARIMA-TARGET-ARCHITECTURE.md),
  [Module-pattern audit](module-pattern-audit.md), [Repository structure](repository-structure.md),
  ADR-009, ADR-012, ADR-013, ADR-014, ADR-017, ADR-018, and the approved design in
  `docs/superpowers/specs/2026-12-30-business-logic-architecture-design.md`.

## 1. Business logic architecture

The accepted target is a single Rust/Axum modular monolith with PostgreSQL as the authoritative
system of record. ADR-018 fixes four logical layers inside the Rust Core container and a
four-container deployment; ADR-012's flat `.rs` layout remains the current implementation until
the staged workspace split lands.

| Target layer | Responsibility | Current implementation (`2947f772`) |
|---|---|---|
| Frontend | User interaction, forms, dashboards | `web/` vanilla HTML/CSS/JS preview. Served by the separate nginx frontend container (`web/Dockerfile`, ADR-017) at `/app/` with same-origin proxy for `/api/`, `/health/`, `/app/config.json`; embedded via `include_str!` at `/app/` for local development. Not a production SPA. Business calls go through `procurementRequest()`. |
| API layer | Routing, validation, request handling | `rust-api/src/main.rs` nests 27 module `.route(...)` routers under `/api/v1` and mounts service routes at top level; `validation.rs` (exact decimals, currency, bounded text), `contract.rs`, `request_context.rs`, `observability.rs`, `logging.rs`. |
| Application layer | Use cases, workflows, transactions, authorization | Thin handlers in module files start with `domain::require_database(&state)`, validate `Idempotency-Key` via `domain::require_idempotency_key`, claim/replay via `domain::claim_idempotency_or_replay`, and orchestrate one `sqlx::Transaction` with in-transaction permission revalidation (`domain::authorize`, `domain::authorize_principal`), `domain::audit`, outbox enqueue and `domain::complete_idempotency`. |
| Domain layer | Business rules, entities, policies, invariants | Rules co-located with each module's handlers plus database constraints/triggers (`NUMERIC(20,4)` exact amounts/quantities, tenant-scoped FKs, append-only audit/posted-document triggers). IDs are `uuid::Uuid`; money/quantities are validated `String` DTOs cast to `::numeric`. No typed IDs or decimal value objects in Rust yet. |
| Infrastructure layer | SQLx, PostgreSQL, OIDC, outbox | SQLx `0.9`; OIDC/JWKS verification in `auth.rs` with bounded `reqwest` clients; transactional outbox with leased delivery in `rust-api/src/bin/outbox-worker.rs`; module-local SQLx queries (no separate repository-trait layer per ADR-012). |
| PostgreSQL | Persistent data, constraints, RLS | Single `public` schema and Alembic lineage (39 revisions, single head `0038_erp_crm_mfg_ext`); 88 application tables mapped to owners; forced RLS on tenant-owned tables; runtime role non-owner `NOBYPASSRLS`. |

## 2. Business modules

The fourteen modules own the files, tables, permissions, events and tests listed in
[`module-ownership.md`](module-ownership.md). Summary of the current state:

| Module | Current Rust implementation | Schema owner (tables) | Status vs full module ownership |
|---|---|---|---|
| Identity | `auth.rs`, `domain.rs`, `request_context.rs`, `main.rs` (`/api/v1/me`) | 6: `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions` | OIDC/JWKS, tenant resolution, RBAC, fail-closed `domain::authorize`; no standalone identity service boundary. |
| Organization | `org_inventory_setup.rs`, `domain.rs` | 3: `tenants`, `branches`, `branch_warehouses` | Tenant/branch master, warehouse assignment; branch-scoped authorization not wired. |
| Finance | `finance.rs`, `finance_ops.rs`, `finance_integrity.rs`, `invoice_posting.rs`, `settlement.rs`, `treasury.rs`, `budget.rs`, `collections.rs`, `credit.rs`, `ap_payment_controls.rs`, `supplier_advances.rs`, `finance_reports.rs`, `finance_statement_reports.rs` | 26 tables (GL, periods, AP/AR, advances, receipts/payments, bank reconciliation, budgets/encumbrances, dunning, AP controls) | GL, AP/AR posting, settlement, treasury, budget, aging/statements; no fixed assets, tax engine, FX policy, credit notes/refunds. |
| Sales | `commerce.rs`, `fulfillment/shipment.rs`, `fulfillment/returns.rs`, `finance_ops.rs`, `invoice_posting.rs` | 8: orders, order lines, invoices, invoice lines, shipments, shipment lines, returns, return lines | Order/invoice capture, confirm, shipment/return posting; no quotes, pricing engine or credit notes; calls inventory tables directly. |
| Procurement | `procurement/mod.rs`, `suppliers.rs`, `purchase_orders.rs`, `goods_receipts.rs`, `purchase_returns.rs` | 7: suppliers, POs/lines, goods receipts/lines, purchase returns/lines | Supplier/PO/approval/receipt/return paths; no EDI/ASN or supplier portal. |
| Inventory | `inventory.rs`, `inventory/uom.rs`, `stock_ops.rs` | 10: items, balances, movements, reservations, adjustments/lines, cycle counts/lines, UOM, UOM conversions | Items, receipts/issues, reservations, movements, adjustments, transfers, cycle counts, UOM, reconciliation repair; no costing/valuation policy or demand planning. |
| Warehouse | `org_inventory_setup.rs`, `inventory.rs`, `stock_ops.rs`, `operations.rs` | 3: `warehouses`, `stock_transfers`, `stock_transfer_lines` | Warehouse master, branch assignment and transfers; no bins/locations, picking or wave planning. |
| POS | `pos.rs`, `pos_close.rs` | 6: registers, sessions, sales/lines, tenders, cash movements | Draft/tender capture, exact-tender checkout with stock issue, session close; external payment authorization/refunds/receipts absent. |
| Manufacturing | `erp_extensions.rs`, `manufacturing.rs` | 5: BOMs/lines, work orders, production runs, machine status events | BOM create/activate, work-order create/release, production run/machine status records; no completion, material consumption, QC, costing or maintenance. |
| HR | `erp_extensions.rs`, `human_rs.rs` | 3: `employees`, `attendance_entries`, `departments` | Employee create, attendance record, departments; no payroll, leave, performance, recruitment or training. |
| CRM | `sales_crm.rs`, `credit.rs` | 5: `customers`, `crm_leads`, `crm_contacts`, `crm_opportunities`, `crm_campaigns` | Customer master, credit exposure, leads/contacts/opportunities/campaigns; no pipeline analytics, service, quotes or campaign execution. |
| Reporting | `finance_reports.rs`, `finance_statement_reports.rs`, `finance_integrity.rs` | 0 (read-only over ledger/subledger) | Receivables/payables aging, trial balance, income statement, balance sheet, account activity, posting-integrity diagnostics; no operational report catalog. |
| Integrations | `erp_extensions.rs`, `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs`, `bin/outbox-worker.rs` | 3: `integration_outbox`, `integration_outbox_tenants`, `ai_agent_runs` | Outbox list/replay, AI proposal-only runs with allowlisted read tool, leased HS-JWT-signed webhook delivery; 13 unversioned event types from 4 producer modules; no versioned registry, inbound receiver (ADR-015) or wired MCP endpoint. |
| Audit | `domain.rs` (`domain::audit`), `observability.rs`, `logging.rs` | 1: `audit_events` | Same-transaction audit records (append-only trigger), structured JSON logs, normalized `x-request-id` correlation; no W3C traceparent/OpenTelemetry export. |

Shared-kernel tables outside module ownership: `idempotency_keys` and `operational_documents`
(2 tables). Total: 88 application tables.

## 3. Business logic ownership

| Ownership rule | Current reality | Target boundary (ADR-018) |
|---|---|---|
| Domain entities and business rules | Co-located in flat `.rs` modules plus PostgreSQL constraints; no per-module entity package or typed value objects. | Each module owns its rules and entities; packed into the owning module/crate during the staged split. |
| Application use cases | Handler functions orchestrate `sqlx::Transaction` in the same module; no separate service layer (ADR-012). | Each module exposes application-service functions; other modules call those functions instead of issuing cross-module SQL. |
| API endpoints and validation | One `routes()` per module registered once in `main.rs` (27 routers); `api/openapi.yaml` is the contract; `validation.rs` holds shared predicates. | Each module owns its endpoints and validation; route registration remains once-only and contract-covered. |
| Database access and migration ownership | Module-local `sqlx::query` and direct cross-module table access in transactional workflows; one shared Alembic lineage. | One Alembic lineage stays; every table has one owner in `module-ownership.md`; direct writes to another module's tables are forbidden. |
| Authorization policies | DB-stored permission codes (`accounting.*`, `ai.agent.*`, `crm.*`, `finance.*`, `fulfillment.*`, `integrations.*`, `inventory.*`, `manufacturing.*`, `organization.*`, `people.*`, `pos.*`, `procurement.*`, `sales.*`, `treasury.*`); checked in-transaction via `domain::authorize` / `authorize_principal`; tenant context transaction-local via `domain::set_tenant`; RLS enforced. | Each module owns its permission policies, reusing the shared authorization primitives. |
| Events and integration contracts | No versioned registry on this baseline. `enqueue_outbox` is duplicated in `erp_extensions.rs`, `human_rs.rs`, `manufacturing.rs`, `sales_crm.rs`; 13 unique unversioned event strings are emitted from those files. Audit actions are not integration events. | Versioned `.v1` event registry with alias-only compatibility for legacy names; explicit producer/consumer contracts; no dual emit. |
| Automated tests | Rust inline `#[cfg(test)]`/`#[tokio::test]` modules in most files plus `rust-api/tests/outbox_worker.rs` and DB-backed qualification scripts under `scripts/qualification/`; no per-module test package. | Each module owns unit/DB/contract tests; workspace split follows tested owner interfaces. |

**Cross-module communication:** Today, cross-domain workflows (for example sales invoice → GL
posting, fulfillment → stock movements, POS checkout → stock issue, purchase receipt → stock
receipt) call shared `domain.rs` helpers and read/write other modules' tables directly inside one
PostgreSQL transaction, under tenant-scoped FKs and permissions. This keeps invariants atomic
but does **not** yet satisfy the target of explicit inter-module interfaces and domain events.
The owner-approved first slice is the versioned `.v1` event registry (in progress on a separate
branch); module-owned service interfaces and the Cargo workspace split follow as staged plans
(Approach B). No separate repository-trait layer is planned (ADR-012/ADR-018).

## 4. Container arrangement

| Component | Target deployment | Current arrangement (`2947f772`) |
|---|---|---|
| Business modules, API, domain rules, database access | **Rust Core container** | Single `arima-api` binary built by `rust-api/Dockerfile` from `rust-api/src/` (27 merged routers), numeric UID `10001:10001`, release digests and Trivy scans in CI. Canonical backend; Railway production still runs the Python compatibility runtime from the root `Dockerfile` until roadmap cutover gates are approved. |
| PostgreSQL | Separate container | Dedicated PostgreSQL service (digest-pinned in CI/dev), authoritative data, constraints and forced RLS; separate migration-owner and runtime roles. |
| Outbox processing | Separate worker process/container | Separate `outbox-worker` binary built by root `Dockerfile.outbox-worker` from `rust-api/src/bin/outbox-worker.rs`; separate `outbox-worker` service in `.devcontainer/compose.yaml`; Railway development worker deployed and polling. |
| Frontend | Separate container | Separate nginx image built by `web/Dockerfile` (digest-pinned `nginx:1.30.8-alpine`, ADR-017); serves `web/` at `/app/`, redirects `/` to `/app/`, exposes `/healthz`, proxies `/api/`, `/health/`, `/app/config.json` to `ARIMA_API_UPSTREAM`. Built, smoke-checked and scanned in qualification CI; local dev still uses the Rust `/app/` embedded preview. |

Recommendation confirmed: modular monolith with domain-driven, clean module boundaries and
independently testable modules; do not create one microservice or container per ERP function.
The four-container topology (Rust Core, PostgreSQL, outbox worker, frontend) is the intended
deployment boundary.

## 5. Staged alignment status

| Step (Approach B) | Status |
|---|---|
| ADR codifying fourteen modules, layers and four containers | Accepted in this change (ADR-018) |
| Module/table ownership index | Documented in `module-ownership.md` (no schema change) |
| Separate frontend container | Landed via PR #183 / ADR-017; development deployment blocked only by Railway free-plan service limit |
| Versioned `.v1` event registry + alias-only compatibility | Implementation exists on a separate unmerged branch; not on `origin/main` |
| Module-owned application interfaces for cross-module writes | Inventory stock-movement interface started (record_stock_movement in `inventory/stock_movements.rs`; callers rewired in shipment/returns/procurement/pos); pending: adjustment, pos_close, residual callers |
| Cargo workspace split by bounded context | Not started; requires its own plan and remote qualification |

## Verification

Read-only mapping against `origin/main` `2947f772`:

- `grep -n '\.merge(' rust-api/src/main.rs` — 27 module routers merged under `/api/v1`.
- `ls migrations/versions/*.py | wc -l` — 39 revisions; single head `0038_erp_crm_mfg_ext`.
- `bash scripts/qualification/check-openapi-coverage.sh` — 187 implemented OpenAPI operations
  matched by 188 registered Rust HTTP routes (2 contract-only operations excluded).
- `grep -rn 'INSERT INTO integration_outbox' rust-api/src` — 4 producer modules; extracted
  `enqueue_outbox` call sites yield 13 unique unversioned event types.
- Table ownership reconciled across every migration `create_table`/table-list constant: 88
  assigned tables, no unassigned table (see `module-ownership.md`).
- `web/Dockerfile`, `web/nginx.conf.template`, `.github/workflows/arima-core-qualification.yml`
  — separate frontend image built, runtime-checked and scanned alongside API/worker.

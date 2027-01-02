# Module and ownership map (fourteen modules)

- Status: verified mapping of the current source tree onto the owner-approved target in
  [ADR-018](adr/ADR-018-fourteen-module-layered-architecture.md) (baseline `origin/main` `2947f772`).
- Scope: current files, routes, tables, permissions, events, tests and gaps for each of the
  fourteen business modules. A mapping entry is not a claim of qualification.
- Related: [Business logic architecture](BUSINESS-LOGIC-ARCHITECTURE.md),
  [Target architecture](ARIMA-TARGET-ARCHITECTURE.md),
  [Module-pattern audit](module-pattern-audit.md), ADR-009, ADR-012, ADR-013, ADR-018.

## 1. Layered responsibility and file ownership

The target keeps four logical layers inside one Rust Core container. Current modules are flat
`.rs` files (ADR-012) until the staged workspace split, but every file belongs to one module.

| Layer | Target responsibility | Current shared primitives and entrypoints |
|---|---|---|
| API | Routing, validation, request handling | `main.rs` (composition root, 27 merged routers, service routes), `contract.rs`, `request_context.rs`, `observability.rs`, `logging.rs`, `validation.rs` |
| Application | Use cases, workflows, transactions, authorization | Handler functions in each module extracting `domain::require_database`, `domain::require_idempotency_key`, `domain::claim_idempotency_or_replay` and orchestrating one `sqlx::Transaction` with `domain::authorize`/`authorize_principal` |
| Domain | Business rules, entities, policies, invariants | Rules co-located in module handlers plus PostgreSQL constraints/triggers; no typed ID or decimal value objects yet (validated `String` DTOs + `NUMERIC` in SQL) |
| Infrastructure | SQLx, PostgreSQL, OIDC, outbox | `auth.rs` (OIDC/JWKS with bounded `reqwest`), `rust-api/src/bin/outbox-worker.rs` (leased delivery), module-local SQLx queries, `integration_outbox` |
| Persistence | Persistent data, constraints, RLS | Alembic `migrations/versions/` — 39 revisions, single head `0038_erp_crm_mfg_ext`; forced RLS on tenant-owned tables; runtime role non-owner `NOBYPASSRLS` |

## 2. Module ownership summary

| Module | Rust files (current ownership) | Application/domain scope today | Tables owned | Permission prefix(es) | Events emitted (current) | Automated tests | Main gaps vs target |
|---|---|---|---|---|---|---|---|
| Identity | `auth.rs`, `domain.rs`, `request_context.rs`, `main.rs` (`/api/v1/me`) | OIDC/JWKS authentication, principal/tenant resolution, RBAC, idempotency, audit primitives | `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions` | Shared RBAC resolution of all module permission codes; no identity-admin routes exist beyond `/api/v1/me` | none (audit only) | `auth.rs`, `domain.rs`, `request_context.rs`, `main.rs` | No standalone identity module boundary; tenant/users/roles managed through auth primitives only |
| Organization | `org_inventory_setup.rs` (branch routes), `domain.rs` | Tenant context, branch master, branch-to-warehouse assignment | `tenants`, `branches`, `branch_warehouses` | `organization.branches.*` | none | `org_inventory_setup.rs` has no `#[cfg(test)]` block; covered by qualification suites | No company/legal-entity model beyond tenants; branch-scoped authorization not wired |
| Finance | `finance.rs`, `finance_ops.rs`, `finance_reports.rs`, `finance_statement_reports.rs`, `finance_integrity.rs`, `invoice_posting.rs`, `settlement.rs`, `treasury.rs`, `budget.rs`, `collections.rs`, `credit.rs`, `ap_payment_controls.rs`, `supplier_advances.rs` | GL, periods, journals, AP/AR, invoice posting, settlement, bank reconciliation, budgets/encumbrances, dunning, credit exposure, AP hold/approval controls, supplier advances, reports | 26 tables: `accounts`, `accounting_periods`, `journal_entries`, `journal_lines`, `supplier_invoices`, `supplier_invoice_lines`, `supplier_payments`, `supplier_payment_allocations`, `supplier_advances`, `supplier_advance_allocations`, `customer_receipts`, `customer_receipt_allocations`, `bank_accounts`, `bank_statement_lines`, `bank_reconciliations`, `bank_reconciliation_lines`, `budgets`, `budget_lines`, `encumbrances`, `encumbrance_lines`, `dunning_levels`, `dunning_actions`, `customer_promises`, `ap_payment_approval_rules`, `ap_payment_approvals`, `ap_vendor_bank_detail_changes` | `accounting.*`, `finance.*`, `treasury.*` | none (audit actions only) | `finance.rs`, `finance_ops.rs`, `finance_reports.rs`, `budget.rs`, `collections.rs`, `credit.rs`, `ap_payment_controls.rs`, `supplier_advances.rs`, `settlement.rs`, `treasury.rs`; `invoice_posting.rs`, `finance_integrity.rs`, `finance_statement_reports.rs` have no inline tests | No fixed assets, tax engine, FX/rate policy, credit notes/refunds, or explicit module service interface; statements/trial balance read ledger tables directly |
| Sales | `commerce.rs` (sales orders), `fulfillment/mod.rs`, `fulfillment/shipment.rs`, `fulfillment/returns.rs`, `finance_ops.rs` (sales invoices), `invoice_posting.rs` (sales posting), `credit.rs` | Sales orders, shipments, sales returns, sales invoices, invoice posting, credit checks | 8 tables: `sales_orders`, `sales_order_lines`, `sales_invoices`, `sales_invoice_lines`, `sales_shipments`, `sales_shipment_lines`, `sales_returns`, `sales_return_lines` (customer master is owned by CRM) | `sales.*`, `fulfillment.shipments.*` | none | `commerce.rs` tests exist; `fulfillment/shipment.rs`, `fulfillment/returns.rs`, `invoice_posting.rs` have no inline tests (covered by qualification scripts only) | No quotations, pricing/discount engine, credit notes; shipment/return posting writes inventory tables directly |
| Procurement | `procurement/mod.rs`, `procurement/suppliers.rs`, `procurement/purchase_orders.rs`, `procurement/goods_receipts.rs`, `procurement/purchase_returns.rs` | Suppliers, purchase orders, approvals, goods receipts, purchase returns | 7 tables: `suppliers`, `purchase_orders`, `purchase_order_lines`, `goods_receipts`, `goods_receipt_lines`, `purchase_returns`, `purchase_return_lines` | `procurement.*` | none | `procurement/mod.rs` only; submodule files have no inline tests | No EDI/ASN or supplier portal; receipts/returns write inventory stock tables directly |
| Inventory | `inventory.rs`, `inventory/uom.rs`, `stock_ops.rs` | Items, stock receipts/issues/reservations/balances, movements, transfers, adjustments, cycle counts, UOM setup, reconciliation repair; Inventory-owned stock-movement application interface | 10 tables: `inventory_items`, `stock_balances`, `stock_movements`, `stock_reservations`, `stock_adjustments`, `stock_adjustment_lines`, `inventory_cycle_counts`, `inventory_cycle_count_lines`, `units_of_measure`, `item_uom_conversions` | `inventory.*` | none (audit actions only) | `inventory.rs`, `stock_ops.rs` | No costing/valuation policy engine or demand planning; stock operations called by other modules' handlers directly; stock-movement application interface started (`record_stock_movement` in `inventory/stock_movements.rs`; callers rewired in shipment/returns/procurement/pos); UOM handlers moved to `inventory/uom.rs` |
| Warehouse | `org_inventory_setup.rs`, `inventory.rs` (warehouse list), `stock_ops.rs` (transfers), `operations.rs` (transfer documents) | Warehouse master, branch assignment, stock transfers | 3 tables: `warehouses`, `stock_transfers`, `stock_transfer_lines` | `inventory.warehouses.*`, `inventory.transfers.*` | none | `inventory.rs`/`stock_ops.rs` tests; no dedicated warehouse module file | No locations/bins, picking, wave planning or slotting |
| POS | `pos.rs`, `pos_close.rs` | Registers, sessions, sales, tenders, cash movements, tender acceptance, stock issue on completed sale, session close | 6 tables: `pos_registers`, `pos_sessions`, `pos_sales`, `pos_sale_lines`, `pos_tenders`, `pos_cash_movements` | `pos.*` | none | `pos.rs`, `pos_close.rs` | External card/mobile payment authorization, receipts printing and automatic journal posting absent; checkout writes inventory stock directly |
| Manufacturing | `manufacturing_planning.rs` (BOM/work-order routes), `manufacturing.rs` | BOM create/activate, work-order create/release, production runs, machine status | 5 tables: `bills_of_material`, `bill_of_material_lines`, `work_orders`, `production_runs`, `machine_status_events` | `manufacturing.*` | `manufacturing.bom.created`, `manufacturing.bom.activated`, `manufacturing.work_order.created`, `manufacturing.work_order.released` (`manufacturing_planning.rs`); `manufacturing.production_run.recorded`, `manufacturing.machine_status.recorded` (`manufacturing.rs`) — canonical `.v1`; legacy names alias-resolved | `manufacturing_planning.rs`, `manufacturing.rs` | No work-order completion/material consumption, QC, costing rollup, maintenance or routing |
| HR | `human_resources.rs` (employee/attendance routes), `human_rs.rs` | Employee create/list, attendance list, department list/get/create | 3 tables: `employees`, `attendance_entries`, `departments` | `people.*` | `people.employee.created`, `people.attendance.recorded` (`human_resources.rs`); `people.department.created` (`human_rs.rs`) — canonical `.v1`; legacy names alias-resolved | `human_resources.rs`, `human_rs.rs` | No payroll, leave, performance, recruitment or training; employee create now lives in `human_resources.rs` rather than `erp_extensions.rs` |
| CRM | `sales_crm.rs`, `credit.rs` (exposure read) | Customer master, credit exposure, leads, contacts, opportunities, campaigns | 5 tables: `customers`, `crm_leads`, `crm_contacts`, `crm_opportunities`, `crm_campaigns` | `crm.*` | `crm.lead.created`, `crm.contact.created`, `crm.opportunity.created`, `crm.campaign.created` (`sales_crm.rs`) — all unversioned | `commerce.rs`, `sales_crm.rs` | No pipeline analytics, service cases, quotes/proposals or campaign execution |
| Reporting | `finance_reports.rs`, `finance_statement_reports.rs`, `finance_integrity.rs` | Aging, trial balance, income statement, balance sheet, account activity, posting integrity | none (reads ledger/subledger tables) | `accounting.journals.read`, `sales.invoices.read`, `finance.supplier_invoices.read` | none | `finance_reports.rs` tests; statement/integrity files have no inline tests | No operational report catalog or materialized reporting store; no cross-module report ownership |
| Integrations | `outbox.rs` (typed emit interface), `human_resources.rs` (outbox list/replay for HR events), `manufacturing_planning.rs` (outbox list/replay for manufacturing events), `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs`, `bin/outbox-worker.rs` | Transactional typed outbox emit interface, outbox administration/replay for HR and manufacturing events, AI proposal-only runs, provider client, allowlisted read tool, leased webhook delivery | 3 tables: `integration_outbox`, `integration_outbox_tenants`, `ai_agent_runs` | `integrations.outbox.*`, `ai.agent.*` | none emitted; consumes all module events for delivery | `outbox.rs`, `human_resources.rs`, `manufacturing_planning.rs`, `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs`, `bin/outbox-worker.rs`, `rust-api/tests/outbox_worker.rs` | Versioned `.v1` event registry in `domain_events.rs` (13 variants, legacy alias-only compatibility), no inbound webhook receiver (ADR-015), no wired MCP endpoint; producers own event contracts and call `outbox::emit` inside their transactions |
| Audit | `domain.rs` (`domain::audit`), `observability.rs`, `logging.rs` | Same-transaction audit records, immutable `audit_events` trigger, structured JSON logs, `x-request-id` correlation | 1 table: `audit_events` | read via privileged paths only | none | `domain.rs`, `observability.rs` | No W3C traceparent/OpenTelemetry export; audit query endpoint not exposed |

Shared kernel tables (not owned by a business module): `idempotency_keys` (transactional
request replay guard) and `operational_documents` (generic draft document capture used by
`operations.rs`). Both remain platform primitives pending an ownership decision if generic draft
capture is retired or moved into the owning modules.

## 3. Table-to-module ownership index (88 application tables)

Every table created by the Alembic lineage maps to one owner; the count below matches the
39 revisions at head `0038_erp_crm_mfg_ext` (including `tenants` and the two shared-kernel
tables). New migrations must state their owning module and update this index.

| Owner | Count | Tables |
|---|---|---|
| Identity | 6 | `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions` |
| Organization | 3 | `tenants`, `branches`, `branch_warehouses` |
| Finance | 26 | `accounts`, `accounting_periods`, `journal_entries`, `journal_lines`, `supplier_invoices`, `supplier_invoice_lines`, `supplier_payments`, `supplier_payment_allocations`, `supplier_advances`, `supplier_advance_allocations`, `customer_receipts`, `customer_receipt_allocations`, `bank_accounts`, `bank_statement_lines`, `bank_reconciliations`, `bank_reconciliation_lines`, `budgets`, `budget_lines`, `encumbrances`, `encumbrance_lines`, `dunning_levels`, `dunning_actions`, `customer_promises`, `ap_payment_approval_rules`, `ap_payment_approvals`, `ap_vendor_bank_detail_changes` |
| Sales | 8 | `sales_orders`, `sales_order_lines`, `sales_invoices`, `sales_invoice_lines`, `sales_shipments`, `sales_shipment_lines`, `sales_returns`, `sales_return_lines` |
| Procurement | 7 | `suppliers`, `purchase_orders`, `purchase_order_lines`, `goods_receipts`, `goods_receipt_lines`, `purchase_returns`, `purchase_return_lines` |
| Inventory | 10 | `inventory_items`, `stock_balances`, `stock_movements`, `stock_reservations`, `stock_adjustments`, `stock_adjustment_lines`, `inventory_cycle_counts`, `inventory_cycle_count_lines`, `units_of_measure`, `item_uom_conversions` |
| Warehouse | 3 | `warehouses`, `stock_transfers`, `stock_transfer_lines` |
| POS | 6 | `pos_registers`, `pos_sessions`, `pos_sales`, `pos_sale_lines`, `pos_tenders`, `pos_cash_movements` |
| Manufacturing | 5 | `bills_of_material`, `bill_of_material_lines`, `work_orders`, `production_runs`, `machine_status_events` |
| HR | 3 | `employees`, `attendance_entries`, `departments` |
| CRM | 5 | `customers`, `crm_leads`, `crm_contacts`, `crm_opportunities`, `crm_campaigns` |
| Reporting | 0 | none (read-only over ledger/subledger tables) |
| Integrations | 3 | `integration_outbox`, `integration_outbox_tenants`, `ai_agent_runs` |
| Audit | 1 | `audit_events` |
| Shared kernel | 2 | `idempotency_keys`, `operational_documents` |

## 4. Domain-event producers and contract gaps

On this baseline every outbox event string is unversioned and the `enqueue_outbox` helper is
duplicated in four modules (`erp_extensions.rs`, `human_rs.rs`, `manufacturing.rs`,
`sales_crm.rs`). Thirteen unique event types are emitted:

| Producer module | Event types |
|---|---|
| HR (`erp_extensions.rs`, `human_rs.rs`) | `people.employee.created`, `people.attendance.recorded`, `people.department.created` |
| Manufacturing (`erp_extensions.rs`, `manufacturing.rs`) | `manufacturing.bom.created`, `manufacturing.bom.activated`, `manufacturing.work_order.created`, `manufacturing.work_order.released`, `manufacturing.production_run.recorded`, `manufacturing.machine_status.recorded` |
| CRM (`sales_crm.rs`) | `crm.lead.created`, `crm.contact.created`, `crm.opportunity.created`, `crm.campaign.created` |

Other modules (Finance, Sales, Procurement, Inventory, Warehouse, POS, Organization, Reporting,
Identity, Audit) emit no outbox events today. Audit actions such as `finance.budget.approved`
or `inventory.cycle_count.posted` are audit-event actions, not integration events.

Target contract: a single versioned event registry (`.v1` names), alias-only mapping for these
legacy unversioned strings, no dual emit, and explicit consumer contracts. Cross-module writes
must move to owner-module application interfaces rather than direct SQL against another
module's tables.

Gap resolved (2027-01-02): All `enqueue_outbox` local wrappers have been removed or migrated to
`outbox::emit` with `DomainEvent::` canonical `.v1` variants:

- `human_rs.rs`: migrated the `people.department.created` call site to `crate::outbox::emit` with
  `DomainEvent::PeopleDepartmentCreated`. The `people.employee.created` and
  `people.attendance.recorded` call sites live in `human_resources.rs` and use
  `DomainEvent::PeopleEmployeeCreated` / `DomainEvent::PeopleAttendanceRecorded` — legacy
  string aliases accepted for old rows.
- `manufacturing.rs`: `enqueue_outbox` function removed; 2 call sites migrated to
  `crate::outbox::emit` with `DomainEvent::ManufacturingProductionRunRecorded` /
  `DomainEvent::ManufacturingMachineStatusRecorded`.
- `sales_crm.rs`: `enqueue_outbox` function removed; 4 call sites migrated to
  `crate::outbox::emit` with `DomainEvent::CrmLeadCreated` / `DomainEvent::CrmContactCreated` /
  `DomainEvent::CrmOpportunityCreated` / `DomainEvent::CrmCampaignCreated`.

No remaining `enqueue_outbox` string-typed wrappers in the codebase. Cross-module write
transition to owner-module application interfaces is the next follow-up item (tracked separately).

## 5. Verification method for this map

Read-only inspection at baseline `2947f772`:

```bash
grep -n '\.merge(' rust-api/src/main.rs            # 27 merged module routers
ls migrations/versions/*.py | wc -l                # 39 revisions
bash scripts/qualification/check-openapi-coverage.sh  # 187 ops matched by 188 routes
grep -rn 'INSERT INTO integration_outbox' rust-api/src  # 4 producer modules
```

Table ownership was reconciled against every `create_table` and table-list constant in
`migrations/versions/`; 88 tables are assigned with no unassigned table. Event names were
extracted from `enqueue_outbox` call sites. Inline test presence was checked for
`#[cfg(test)]` / `#[test]` / `#[tokio::test]` per file; absence of inline tests does not imply
absence of qualification coverage, and presence does not imply a passing qualified run.

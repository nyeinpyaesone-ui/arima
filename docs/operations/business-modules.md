# Operational business modules

This slice adds tenant-scoped draft-document capture and list APIs for the next ARIMA domains.

| Domain | API | Permission prefix | Document type |
|---|---|---|---|
| Sales orders | `/api/v1/sales/orders` | `sales.orders.*` | `SALES_ORDER` |
| Fulfillment | `/api/v1/fulfillment/shipments` | `fulfillment.shipments.*` | `SHIPMENT` |
| Sales returns | `/api/v1/sales/returns` | `sales.returns.*` | `SALES_RETURN` |
| Accounts receivable | `/api/v1/finance/receivables` | `finance.receivables.*` | `RECEIVABLE` |
| Accounts payable | `/api/v1/finance/payables` | `finance.payables.*` | `PAYABLE` |
| Treasury | `/api/v1/treasury/documents` | `treasury.documents.*` | `TREASURY` |
| Warehouse transfers | `/api/v1/inventory/transfers` | `inventory.transfers.*` | `WAREHOUSE_TRANSFER` |

Each endpoint supports GET (tenant-scoped list, capped at 500) and POST (create a DRAFT document). POST requires a valid `Idempotency-Key` (8–200 characters) and a JSON object with `document_number`; optional fields are `party_id`, `source_warehouse_id`, `target_warehouse_id`, `amount` (decimal string), `currency` (default MMK), and object-valued `payload`. Amounts remain PostgreSQL NUMERIC values; clients must not use floating-point arithmetic for money.

All writes re-check tenant-scoped permissions inside the PostgreSQL transaction and commit the document, audit event and idempotency result together. The new table has forced row-level security and tenant-scoped foreign keys for users and warehouses.

## Explicit scope boundary

This is the first document-capture slice, not a complete posting/settlement implementation. Documents remain DRAFT; the schema currently permits cancellation only. It does not yet decrement stock for shipments, reverse stock for returns, post invoices or supplier bills to the general ledger, allocate/settle receivables or payables, reconcile bank statements, or execute warehouse stock movements. Those state transitions require separate ledger/stock transaction workflows and concurrency/replay integration tests before production use. Do not interpret the presence of these routes as financial or inventory posting qualification.


## Typed ERP module implementation — 2026-12-02

- CRM: tenant-scoped customer master data with code uniqueness, credit limit and currency constraints; GET/POST /api/v1/crm/customers.
- Sales: sales order headers and itemized lines with tenant-bound customer/item references, decimal quantity/price/discount constraints and atomic idempotent draft creation; GET/POST /api/v1/sales/orders.
- Finance document capture: sales invoices with itemized lines and database-checked subtotal equality; supplier invoices with optional purchase-order line references; customer receipt drafts and supplier payment drafts. Routes: /api/v1/sales/invoices, /api/v1/finance/supplier-invoices, /api/v1/finance/customer-receipts, /api/v1/finance/supplier-payments.
- Inventory operations: stock transfer drafts with itemized lines and an explicit post action. Posting creates paired outbound/inbound stock movements in one PostgreSQL transaction; source stock constraints reject insufficient stock. Routes: /api/v1/inventory/stock/transfers and /api/v1/inventory/stock/transfers/{id}/post.
- Inventory control: stock adjustment drafts with reason, direction, quantity and optional unit cost; posting writes append-only stock movements atomically. Routes: /api/v1/inventory/stock/adjustments and /api/v1/inventory/stock/adjustments/{id}/post.
- Treasury: tenant-scoped bank account records and idempotent statement-line imports with unique external references; routes /api/v1/treasury/bank-accounts and /api/v1/treasury/bank-statements/lines.
- Supporting schema: supplier invoice lines, customer receipt allocations, supplier payment allocations, bank reconciliation headers/lines, branch-to-warehouse assignments, units of measure and item-specific UOM conversion factors.

All new tenant-owned tables use forced RLS and are included in the runtime security catalog check. Amounts and quantities are handled as decimal strings and PostgreSQL NUMERIC, not binary floating point.

## Remaining posting and qualification boundary

- Sales invoices, supplier invoices, customer receipts and supplier payments are draft capture only. Invoice/payment posting, ledger journal generation, allocations, partial settlement, overpayment handling, credit notes, void/reversal and aging reports remain to be implemented.
- Bank statement import exists, but true reconciliation is not complete. It needs an authoritative internal cashbook/ledger transaction model, matching rules, variance handling, lock/close workflow and journal integration.
- Branch and UOM supporting tables exist; branch-scoped authorization/accounting and conversion use in stock/order transactions are not yet wired into the APIs.
- Stock transfers and adjustments now have posting routes, but require PostgreSQL integration tests for concurrency, duplicate lines, insufficient stock rollback, same-item multi-line behavior, idempotent replay and append-only movement evidence.
- Sales order fulfillment/shipment, returns and purchase returns still need explicit stock reservation/consumption/reversal workflows and lifecycle state transitions.
- Customer credit exposure/limit enforcement, pricing/tax policy, approval workflow, POS sessions/tenders/cash drawer, barcode, discounts and daily closing are not complete.
- The current generic operational-document routes are draft capture only; they must not be treated as authoritative posting records.
- Migration 0009 and all new Rust modules must pass exact-head formatting, Clippy, compile, migration-upgrade, runtime-role RLS, API contract and PostgreSQL integration tests before use outside isolated development.

No production deployment or remote database migration is part of this implementation.

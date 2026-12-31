# Operational business modules

> **Scope note (2026-12-31):** this page preserves the dated implementation-slice notes below
> (draft capture through stock-projection repair). For the current fourteen-module ownership
> map — files, tables, permissions, events, tests and gaps — see
> [`../architecture/module-ownership.md`](../architecture/module-ownership.md) and
> [`../architecture/BUSINESS-LOGIC-ARCHITECTURE.md`](../architecture/BUSINESS-LOGIC-ARCHITECTURE.md).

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

- CRM: tenant-scoped customer master data with code uniqueness, credit limit and currency constraints; GET/POST /api/v1/crm/customers. Positive credit limits are enforced at sales-order confirmation and direct sales-invoice creation; GET /api/v1/finance/customers/{customer_id}/credit-exposure reports exposure and available credit (a zero limit disables credit control).
- Sales: sales order headers and itemized lines with tenant-bound customer/item references, decimal quantity/price/discount constraints and atomic idempotent draft creation; GET/POST /api/v1/sales/orders.
- Finance document capture: sales invoices with itemized lines and database-checked subtotal equality; supplier invoices with optional purchase-order line references; customer receipt drafts and supplier payment drafts. Routes: /api/v1/sales/invoices, /api/v1/finance/supplier-invoices, /api/v1/finance/customer-receipts, /api/v1/finance/supplier-payments.
- Inventory operations: stock transfer drafts with itemized lines and an explicit post action. Posting creates paired outbound/inbound stock movements in one PostgreSQL transaction; source stock constraints reject insufficient stock. Routes: /api/v1/inventory/stock/transfers and /api/v1/inventory/stock/transfers/{id}/post.
- Inventory control: stock adjustment drafts with reason, direction, quantity and optional unit cost; posting writes append-only stock movements atomically. Routes: /api/v1/inventory/stock/adjustments and /api/v1/inventory/stock/adjustments/{id}/post.
- Treasury: tenant-scoped bank account records and idempotent statement-line imports with unique external references; routes /api/v1/treasury/bank-accounts and /api/v1/treasury/bank-statements/lines.
- Supporting schema: supplier invoice lines, customer receipt allocations, supplier payment allocations, bank reconciliation headers/lines, branch-to-warehouse assignments, units of measure and item-specific UOM conversion factors.

All new tenant-owned tables use forced RLS and are included in the runtime security catalog check. Amounts and quantities are handled as decimal strings and PostgreSQL NUMERIC, not binary floating point.

## Remaining posting and qualification boundary

- Sales invoices and supplier invoices have ledger-posting routes; customer receipts and supplier payments have allocation-backed settlement posting. Credit notes, refunds, reversals, partial/unapplied cash policy, aging and automated tax/account mapping remain outstanding.
- Bank statement reconciliation is implemented as an exact-match workflow against immutable posted journal lines, with period balance checks and same-transaction audit/idempotency. It remains unqualified until PostgreSQL integration and concurrency tests pass.
- Branch and UOM supporting tables exist; branch-scoped authorization/accounting and conversion use in stock/order transactions are not yet wired into the APIs.
- Stock transfers and adjustments now have posting routes, but require PostgreSQL integration tests for concurrency, duplicate lines, insufficient stock rollback, same-item multi-line behavior, idempotent replay and append-only movement evidence.
- Sales order fulfillment/shipment, returns and purchase returns still need explicit stock reservation/consumption/reversal workflows and lifecycle state transitions.
- Customer credit exposure/limit enforcement and exposure reporting exist for sales-order confirmation and direct sales invoices; AR collections Phase 1 adds overdue worklist, dunning levels/actions and promise-to-pay. Automated dunning schedules/notifications, write-off approval, credit-limit change approval/history, pricing/tax policy, approval workflow, POS sessions/tenders/cash drawer, barcode, discounts and daily closing are not complete.
- The current generic operational-document routes are draft capture only; they must not be treated as authoritative posting records.
- Migration 0009 and all new Rust modules must pass exact-head formatting, Clippy, compile, migration-upgrade, runtime-role RLS, API contract and PostgreSQL integration tests before use outside isolated development.

No production deployment or remote database migration is part of this implementation.


## POS, branch and unit-of-measure slices — 2026-12-02

- POS schema: tenant-scoped registers, one-open-session-per-register constraint, sessions, sale headers/lines, tenders and cash movement records. Migration 0010_pos_core.
- POS API: register list/create, session list/open, draft sale list/create and pending tender capture. Routes: /api/v1/pos/registers, /api/v1/pos/sessions, /api/v1/pos/sales and /api/v1/pos/sales/{sale_id}/tenders.
- Organization API: branch list/create and branch-to-warehouse assignment. Routes: /api/v1/organization/branches and /api/v1/organization/branches/{branch_id}/warehouses/{warehouse_id}.
- Inventory setup API: UOM list/create and item-specific conversion list/create. Routes: /api/v1/inventory/uom and /api/v1/inventory/uom/conversions.

POS remains a draft/tender-capture slice: tender authorization/settlement, checkout, stock reservation/consumption, sales journal posting, cash drawer reconciliation, shift close and receipt printing are not implemented. The schema's cash movement table is not yet wired to the session APIs. Branch-level permission scoping and UOM conversion use in order/stock calculations are also pending. These routes must not be used as a complete POS checkout or daily-close system.


## Fulfillment and returns — 2026-12-02

- Migration 0011_fulfillment_returns adds tenant-scoped sales shipments and shipment lines, sales returns and return lines, and purchase returns and return lines. All six tables use forced RLS and are included in the runtime catalog assertion.
- Sales orders now have an explicit confirm action. Shipments require a confirmed sales order, and posting checks remaining ordered quantity under row locks before recording outbound stock movements.
- Sales returns require a posted shipment and post inbound stock movements. Purchase returns require a posted goods receipt and post outbound stock movements. Return quantities are checked against original source quantities less prior posted returns under row locks.
- Routes: POST /api/v1/sales/orders/{id}/confirm; GET/POST /api/v1/fulfillment/shipments; POST /api/v1/fulfillment/shipments/{id}/post; GET/POST /api/v1/sales/returns; POST /api/v1/sales/returns/{id}/post; GET/POST /api/v1/procurement/returns; POST /api/v1/procurement/returns/{id}/post.

These workflows update inventory and audit/idempotency records atomically. They do not yet create sales credit notes, supplier credit notes, AR/AP adjustments or corresponding general-ledger journals. Dedicated PostgreSQL integration tests for concurrent partial shipments/returns, stock rollback, over-shipment/over-return rejection and idempotent replay remain required.

## POS tender settlement and session close — 2026-12-02

- Migration `0012_pos_session_close` adds expected cash, counted-cash variance and close-note fields to POS sessions, plus `pos.tenders.accept` and `pos.sessions.close` permissions.
- `POST /api/v1/pos/tenders/{tender_id}/accept` accepts a pending tender only while its sale is draft and its session is open. Accepted tenders may not exceed the sale total.
- When accepted tenders exactly equal the sale total, the sale is completed and grouped item quantities are issued from the register's assigned warehouse in the same PostgreSQL transaction. Insufficient stock rejects and rolls back tender acceptance, stock movements, sale state, audit and idempotency writes.
- `POST /api/v1/pos/sessions/{session_id}/close` refuses to close a session with draft sales or pending tenders. Expected cash is calculated from opening float, accepted CASH tenders, cash-in, cash-out and refunds; the submitted physical count and variance are persisted with the close audit event.
- Both state transitions require tenant permission revalidation, idempotency keys and same-transaction audit records.

This adds the first POS checkout/stock-consumption and cash-count close path. It is not yet a complete payment integration or finance posting system: external card/mobile payment authorization and callbacks, automatic sales journal posting, refund workflows, cash drawer movement APIs, shift-level reporting, concurrency/integration tests and end-to-end receipt verification remain outstanding. Exact-head Rust compilation, Clippy, migration execution and PostgreSQL integration qualification are still blocked by the previously observed Actions startup failures; these changes must not be treated as production-qualified.

## POS checkout and drawer controls — 2026-12-02

- Added migration 0012 for POS session expected cash, cash variance, close note, and permissions for tender acceptance, session close and cash drawer movement capture.
- Added an idempotent tender acceptance action. A sale is completed only when accepted tenders exactly equal the sale total; stock issues are written in the same transaction as tender acceptance and sale completion.
- Added idempotent cash drawer movement capture for CASH_IN, CASH_OUT and REFUND. Movements require an open session and are audit-recorded.
- Added session close with a row lock, rejection of draft sales or pending tenders, expected-cash calculation and persisted physical-count variance.
- Amount validation uses decimal strings and PostgreSQL NUMERIC; no floating-point arithmetic is used for money.
- This implementation is not production-qualified. Exact-head Actions runs 46800268792 and 46800270937 failed at workflow startup with zero jobs. Formatting, Clippy, compile, Alembic upgrade, PostgreSQL integration, RLS and concurrency tests have not executed.


## Invoice-to-ledger posting — 2026-12-02

- Added migration 0013 with tenant-scoped journal links on sales and supplier invoices and dedicated posting permissions.
- Added `POST /api/v1/sales/invoices/{invoice_id}/post` and `POST /api/v1/finance/supplier-invoices/{invoice_id}/post`.
- Posting requires an open accounting period, an effective date inside that period, active tenant-local ledger accounts with compatible account types, and a valid idempotency key.
- Sales posting debits receivables, credits revenue, and credits tax payable when tax is non-zero. Supplier posting debits an expense/asset account, debits recoverable tax when non-zero, and credits payables.
- Journal creation, balanced journal posting, invoice state transition, audit event, idempotency response and invoice-to-journal link are committed in one database transaction.
- Account mappings are explicit per request; no unverified default chart-of-accounts mapping is assumed.
- This is an initial invoice posting slice, not complete AR/AP. Receipt/payment allocations and posting, credit notes, refunds, bank reconciliation, inventory valuation/COGS, and automated tax/account mapping remain outstanding.
- Exact-head Rust formatting, Clippy, compile, Alembic upgrade, PostgreSQL integration, RLS and concurrency qualification remain blocked until GitHub Actions creates jobs.


## AR/AP cash settlement posting — 2026-12-02

- Added migration 0014 with bank-account-to-ledger mapping and journal links for customer receipts and supplier payments.
- Added controlled bank ledger mapping through `PUT /api/v1/treasury/bank-accounts/{bank_account_id}/ledger-account`; only an active tenant-local ASSET account can be mapped.
- Added `POST /api/v1/finance/customer-receipts/{receipt_id}/post` and `POST /api/v1/finance/supplier-payments/{payment_id}/post`.
- Posting requires a mapped active bank account, a tenant-local AR/AP control account of the expected type, an open accounting period containing the settlement date, and allocations that exactly equal the payment amount.
- Allocations are locked in deterministic invoice-ID order, restricted to posted invoices for the same party and currency, and checked against the remaining outstanding balance.
- Journal posting, settlement allocation rows, document status, bank-account/journal links, audit and idempotency response are committed atomically.
- Remaining finance gaps include credit notes, customer refunds, supplier debit notes, partial/unapplied cash policy, payment reversals, FX, bank statement matching/reconciliation, tax configuration, inventory valuation and COGS.
- These changes remain unqualified until Rust fmt/Clippy/build/tests, migration execution, PostgreSQL RLS and concurrency checks run successfully on the exact head.


## Bank statement reconciliation — 2026-12-03

- Migration `0017_bank_reconciliation` links each reconciliation line to one immutable posted `journal_lines` row using a tenant-scoped foreign key and unique constraint.
- `POST /api/v1/treasury/bank-reconciliations` accepts the bank account, statement period, opening/closing balances and explicit statement-line-to-journal-line matches.
- Reconciliation requires an active bank account mapped to an active tenant-local ASSET ledger account. Every imported statement line in the period must be matched exactly once.
- Each match must agree on signed amount (ledger debit less credit), effective date and currency; a journal line cannot be reused by another reconciliation.
- Opening and closing statement balances must equal the corresponding posted-ledger balances, and statement lines must roll forward to the supplied closing balance.
- The operation uses a serializable PostgreSQL transaction, locks the bank account, statement lines and matched journal lines, and commits the completed reconciliation, statement flags, audit event and idempotency response atomically.
- Permission: `treasury.bank_reconciliations.create`. No automatic fuzzy matching, unexplained variance posting, or bank-fee journal creation is performed.
- Exact-head Rust formatting, Clippy, compilation, migration-upgrade, RLS and PostgreSQL integration/concurrency tests have not been run in this environment. This slice is not production-qualified.


## Financial posting integrity hardening — 2026-12-04

- Invoice posting now revalidates the document equation (subtotal + tax = total) with PostgreSQL NUMERIC and rejects negative tax or non-positive totals.
- Before creating a journal, invoice posting re-aggregates persisted invoice lines and requires at least one line whose exact sum equals the stored subtotal. This prevents stale or altered line data from being posted against an inconsistent header.
- Migration 0018_financial_document_immutability adds database triggers for sales/supplier invoices, customer receipts, supplier payments, invoice lines and settlement allocations. Once a document is POSTED, its header and child evidence cannot be inserted, updated or deleted.
- Child-row triggers lock the owning document row before checking its state. This serializes child mutations against the transition to POSTED and closes the race where a line/allocation could change while posting was committing.
- Journal balance validation and posted-journal immutability remain enforced by the finance-core database triggers; settlement allocation checks continue to lock invoices in deterministic ID order and compare against posted allocations.

This hardening is committed to the default branch, but it is not yet qualified. The GitHub connector returned no push workflow runs or commit status checks for the latest commit. Alembic upgrade/downgrade, Rust formatting, Clippy, compilation, PostgreSQL trigger behavior, tenant/RLS isolation, concurrent line mutation versus posting, duplicate replay, and rollback tests remain required. No production database migration or deployment was performed.


## AR/AP aging and general-ledger trial balance reports — 2026-12-04

- Added read-only `GET /api/v1/finance/reports/receivables-aging` and `GET /api/v1/finance/reports/payables-aging` endpoints. Both report posted invoices only, subtract allocations from posted receipts/payments, and return invoice-level outstanding balances plus currency-separated current, 1–30, 31–60, 61–90 and over-90-day buckets.
- Added `GET /api/v1/accounting/reports/trial-balance`, aggregating posted journal lines through an optional `as_of=YYYY-MM-DD` date. Draft journals are excluded from account balances and debit/credit totals are compared using PostgreSQL NUMERIC.
- Reports are tenant-scoped, revalidate permissions inside a transaction, preserve money values as decimal strings, and default the report date to the database's current date. No balances are written or adjusted by these report endpoints.
- Permissions reuse existing read scopes: `sales.invoices.read`, `finance.supplier_invoices.read` and `accounting.journals.read`.
- These endpoints are implemented but not qualified: Rust formatting, Clippy, compilation, route/API tests, PostgreSQL integration, RLS-negative tests and reconciliation fixtures remain required.


## Financial statements, account activity and posting diagnostics — 2026-12-04

- `GET /api/v1/accounting/reports/income-statement?from_date=YYYY-MM-DD&as_of=YYYY-MM-DD` returns posted revenue and expense account activity and net income, grouped by currency. The default period starts at the database current year's first day.
- `GET /api/v1/accounting/reports/balance-sheet?as_of=YYYY-MM-DD` returns posted asset, liability and equity balances, grouped by currency. It is explicitly a pre-closing view; revenue and expense balances are not silently treated as retained earnings.
- `GET /api/v1/accounting/accounts/{account_id}/activity?from_date=YYYY-MM-DD&as_of=YYYY-MM-DD` returns the selected account's posted journal-line activity.
- `GET /api/v1/finance/reports/posting-integrity` checks posted sales invoices, supplier invoices, customer receipts and supplier payments for missing/unposted journals, currency mismatches, journal amount mismatches and settlement allocation mismatches.
- Trial balance and statements preserve currency boundaries. No cross-currency totals are calculated because the current ledger does not define an authoritative FX conversion/rate policy.
- All new reporting routes are read-only, tenant-scoped and use the existing `accounting.journals.read` permission. Monetary values are returned as decimal strings.
- These routes are implemented but not qualified. Rust formatting, Clippy, compilation, endpoint tests, PostgreSQL integration, RLS-negative tests, multi-currency fixtures and reconciliation fixtures remain outstanding.

- The posting-integrity endpoint is diagnostic only: it reports discrepancies and never repairs or rewrites financial records. Investigate each exception and use a controlled correction/reversal workflow.
- Income-statement date ranges reject invalid dates and ranges where `from_date` is later than `as_of`.


## Stock projection reconciliation repair — 2026-12-19

- `POST /api/v1/inventory/stock/reconciliation/repair` rebuilds tenant-scoped `stock_balances` projections from the append-only `stock_movements` ledger and active `stock_reservations` ledger when the read-only reconciliation endpoint reports drift.
- The repair requires `inventory.stock.reconcile` (migration `0029_stock_reconciliation_repair`), an `Idempotency-Key`, and a non-empty reason of at most 500 characters.
- The operation runs in a serializable PostgreSQL transaction and calls the tenant-context-checked `SECURITY DEFINER` function `public.arima_repair_stock_balances(uuid)` with a pinned `search_path`. The runtime role receives only function `EXECUTE`; direct runtime `INSERT`/`UPDATE`/`DELETE` on `stock_balances` remains revoked. The function locks existing balance rows in stable warehouse/item order and upserts each detected projection from the ledgers; constraint or serialization failures roll back.
- Repaired rows record previous and ledger values in the idempotent response and in an immutable `stock_reconciliation.repaired` audit event with the supplied reason. When no drift exists, it returns `status: RECONCILED` with zero repairs and creates no stock or financial mutation.
- Stock movements and reservations remain append-only; the repair never creates, updates, or deletes ledger movements, reservations, or financial journals. Reservations exceeding ledger on-hand are rejected rather than silently adjusted.
- Qualification status: source implementation and PostgreSQL-backed integration coverage are added; exact-head Rust formatting, Clippy, migration upgrade/downgrade, RLS-negative, concurrency and independent review must still pass on the exact PR head.

# ARIMA API integration contract

## API base and current implementation boundary

- Identity endpoint: `/api/v1/me`.
- ERP business route paths in this document (for example, `/procurement/suppliers` and `/sales/orders`) are mounted at the API origin exactly as written; do not add an implicit `/api/v1` prefix.
- Local Rust API: `http://localhost:8000`.
- Rust source implements identity, accounting, inventory, procurement, customer/sales-order and shipment workflows.
- Finance, inventory and procurement handlers are not yet qualified until exact-head formatting, Clippy, compilation, PostgreSQL integration, tenant-isolation and API contract tests pass. Python/FastAPI remains the parity reference until those gates pass.
- The repository includes a static browser preview under `web/`, embedded by the Rust API at `/app/`. The overview and non-workflow pages retain illustrative demo data. Procurement and Sales & Fulfillment screens connect to tenant-scoped Rust APIs using an in-memory OIDC access token; browser E2E coverage remains pending.

## Authentication and mutation conventions

Protected endpoints require `Authorization: Bearer <OIDC access token>`. The token must pass issuer, audience, signature, expiry, subject and tenant-claim validation. The API resolves the issuer/subject mapping to an active local user and tenant, then checks tenant-scoped permissions.

Every mutation requires an `Idempotency-Key` (8–200 characters). Reuse it only to retry the same logical request. Decimal quantities and prices are strings; PostgreSQL NUMERIC is authoritative. Never use floating-point arithmetic for money or stock quantities.

## PHP integration client

A thin Composer client is available at [`integrations/php-client`](../../integrations/php-client/README.md).
It forwards the user's OIDC access token to Rust and preserves the route paths
listed in this contract. It does not connect directly to PostgreSQL or Supabase,
implement ERP business rules, or retry mutations automatically. HTTPS is
required except for loopback development URLs. See its README for installation,
configuration, typed errors, idempotency requirements and unit tests.

## PHP integration client

A thin Composer client is available at [`integrations/php-client`](../../integrations/php-client/README.md).
It forwards the user's OIDC access token to Rust and preserves the route paths
listed in this contract. It does not connect directly to PostgreSQL or Supabase,
implement ERP business rules, or retry mutations automatically. HTTPS is
required except for loopback development URLs. See its README for installation,
configuration, typed errors, idempotency requirements and unit tests.

## Procurement — implemented source, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET | `/procurement/suppliers` | `procurement.suppliers.read` |
| POST | `/procurement/suppliers` | `procurement.suppliers.create` |
| GET | `/procurement/purchase-orders` | `procurement.purchase_orders.read` |
| GET | `/procurement/purchase-orders/{id}` | `procurement.purchase_orders.read` |
| POST | `/procurement/purchase-orders` | `procurement.purchase_orders.create` |
| POST | `/procurement/purchase-orders/{id}/approve` | `procurement.purchase_orders.approve` |
| GET | `/procurement/goods-receipts` | `procurement.goods_receipts.read` |
| POST | `/procurement/goods-receipts` | `procurement.goods_receipts.post` |
| GET | `/procurement/returns` | `procurement.returns.read` |
| POST | `/procurement/returns` | `procurement.returns.create` |
| POST | `/procurement/returns/{id}/post` | `procurement.returns.create` |

Purchase orders are created in DRAFT and require explicit approval before receiving. Receipt posting locks the purchase order and its lines, rejects over-receipt, writes an immutable goods-receipt record, inserts inventory stock movements, updates received quantities and commits the audit/idempotency records in one PostgreSQL transaction. Stock balances remain maintained by the existing database trigger.

Receipt corrections are not destructive edits. Purchase returns are created against posted goods receipts and their original receipt lines; posting locks the source documents, caps cumulative returned quantity at the received quantity, and issues stock from the original receipt warehouse in the same audited transaction. Browser return entry currently submits one source line at a time.

The `/app/` browser workspace includes authenticated procurement and sales/fulfillment screens. Access tokens are held in page memory only; users must reconnect after reload. Inventory item and warehouse selectors use tenant-scoped read endpoints. The overview dashboard and other non-workflow pages remain illustrative demo data.


## Customer, sales and fulfillment — implemented source, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET | `/crm/customers` | `crm.customers.read` |
| POST | `/crm/customers` | `crm.customers.create` |
| GET | `/sales/orders` | `sales.orders.read` |
| POST | `/sales/orders` | `sales.orders.create` |
| POST | `/sales/orders/{id}/confirm` | `sales.orders.confirm` |
| GET | `/fulfillment/shipments` | `fulfillment.shipments.read` |
| POST | `/fulfillment/shipments` | `fulfillment.shipments.create` |
| POST | `/fulfillment/shipments/{id}/post` | `fulfillment.shipments.create` |
| GET | `/sales/returns` | `sales.returns.read` |
| POST | `/sales/returns` | `sales.returns.create` |
| POST | `/sales/returns/{id}/post` | `sales.returns.create` |

The browser Sales & Fulfillment screen supports customer registration, single-line sales-order creation, explicit confirmation, draft shipment creation and shipment posting. The sales-order read response includes each line's ordered, posted-shipped and remaining quantities, represented as decimal strings. Shipment posting is the inventory-affecting step: the Rust transaction rechecks the confirmed order, remaining line quantity and stock availability before writing outbound stock movements, audit and idempotency records. The UI does not calculate financial totals or claim revenue recognition; invoice creation/posting and payment allocation remain separate finance workflows. The browser currently submits one order line and one shipment line at a time, while the APIs accept multiple lines. Sales returns are created against posted shipment lines; posting enforces cumulative return quantity not exceeding the shipped quantity and writes an inbound stock movement to the shipment warehouse. The browser currently submits one return line at a time.

## Finance — implemented posting endpoints, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET / POST | `/sales/invoices` | `sales.invoices.read` / `sales.invoices.create` |
| POST | `/sales/invoices/{invoice_id}/post` | `sales.invoices.post` |
| GET / POST | `/finance/supplier-invoices` | `finance.supplier_invoices.read` / `finance.supplier_invoices.create` |
| POST | `/finance/supplier-invoices/{invoice_id}/post` | `finance.supplier_invoices.post` |
| GET / POST | `/finance/customer-receipts` | `finance.customer_receipts.read` / `finance.customer_receipts.create` |
| POST | `/finance/customer-receipts/{receipt_id}/post` | `finance.customer_receipts.post` |
| GET / POST | `/finance/supplier-payments` | `finance.supplier_payments.read` / `finance.supplier_payments.create` |
| POST | `/finance/supplier-payments/{payment_id}/post` | `finance.supplier_payments.post` |
| GET | `/accounting/accounts` | `accounting.accounts.read` |
| GET | `/accounting/periods` | `accounting.periods.read` |
| GET | `/treasury/bank-accounts` | `treasury.bank_accounts.read` |

Invoice posting requires an open accounting period containing the effective date and compatible active ledger account types. The API creates and posts a balanced journal and transitions the invoice in one tenant-scoped transaction. Settlement posting requires an active mapped bank account, compatible control account, open period, posted invoices for the same party/currency, allocations summing exactly to the settlement amount, and no allocation beyond outstanding invoice balances. Journal, allocation, document status, audit and idempotency commit together. The current browser settlement form exposes one invoice allocation per submission; the API accepts multiple allocations. Finance posting and settlement remain unqualified until PostgreSQL integration, concurrency, RLS-negative and subledger-to-GL reconciliation tests pass.

## Existing accounting endpoints

| Method | Path |
|---|---|
| POST / GET | `/accounting/accounts` |
| POST / GET | `/accounting/periods` |
| POST | `/accounting/periods/{period_id}/close` |
| POST | `/accounting/journals` |
| POST | `/accounting/journals/{journal_id}/post` |
| GET | `/accounting/journals/{journal_id}` |

## Existing inventory endpoints

| Method | Path |
|---|---|
| POST / GET | `/inventory/warehouses` |
| POST / GET | `/inventory/items` |
| POST | `/inventory/stock/receipts` |
| POST | `/inventory/stock/issues` |
| POST | `/inventory/stock/reservations` |
| POST | `/inventory/stock/reservations/{id}/release` |
| POST | `/inventory/stock/reservations/{id}/consume` |
| GET | `/inventory/stock/balances` |
| GET | `/inventory/stock/movements` |
| GET | `/inventory/stock/reconciliation` |


`GET /inventory/stock/reconciliation` compares each tenant stock balance projection against the immutable movement ledger and active reservation records. It is read-only: it reports `RECONCILED` or `DRIFT_DETECTED` with exact decimal-string differences. It does not repair balances; corrections must use an approved, audited stock-adjustment workflow after the discrepancy is investigated.

## Integration boundaries

PostgreSQL owns business and financial truth. Redis may support bounded cache, rate limits or coordination but must never own idempotency, stock, orders, receipts or ledger truth. Supabase Auth is an OIDC identity provider; local tenant/user/role mapping and PostgreSQL RLS remain authoritative for ERP authorization. Cross-domain events must use a transactional outbox before asynchronous delivery. Do not introduce a broker or microservice split without measured need.

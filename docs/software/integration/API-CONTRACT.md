# ARIMA API integration contract

## API base and current implementation boundary

- Identity endpoint: `/api/v1/me`.
- ERP business routes are mounted under `/api/v1`; use paths such as `/api/v1/procurement/suppliers` and `/api/v1/sales/orders`. Health and internal observability endpoints remain at the API origin: `/health/live`, `/health/startup`, `/health/ready` and `/metrics`.
- Local Rust API: `http://localhost:8000`.
- Rust source implements identity, accounting, inventory, procurement, customer/sales-order and shipment workflows.
- Contract-only operations: `x-arima-status: contract-only` marks documented operations that are not implemented or routed. `GET` and `POST /api/v1/accounts` are contract-only placeholders; the implemented chart-of-accounts resource is `/api/v1/accounting/accounts` (GET and POST). No alias route is registered for `/api/v1/accounts`, and clients must not call contract-only paths. `scripts/qualification/check-openapi-coverage.sh` enforces that every `implemented` operation has a registered Rust route, that contract-only operations are never registered, and excludes contract-only operations from implemented coverage.
- Finance, inventory and procurement handlers are not yet qualified until exact-head formatting, Clippy, compilation, PostgreSQL integration, tenant-isolation and API contract tests pass. Python/FastAPI remains the parity reference until those gates pass.
- The repository includes a static browser preview under `web/`, embedded by the Rust API at `/app/`. Screens connect to tenant-scoped Rust APIs using an in-memory OIDC access token, including a read-only Overview composed from sales, procurement, inventory and financial read endpoints; browser E2E coverage remains pending.

## Authentication and mutation conventions

Protected endpoints require `Authorization: Bearer <OIDC access token>`. The token must pass issuer, audience, signature, expiry, subject and tenant-claim validation. The API resolves the issuer/subject mapping to an active local user and tenant, then checks tenant-scoped permissions.

Every mutation requires an `Idempotency-Key` (8–200 characters). After authentication (and JSON parsing for endpoints with a request body), missing, blank, or invalid keys are rejected with `400` (`INVALID_REQUEST`) before request-body field validation. Reuse a key only to retry the same logical request. Decimal quantities and prices are strings; PostgreSQL NUMERIC is authoritative. Never use floating-point arithmetic for money or stock quantities.

## Versioning, correlation and errors

- **Versioning:** the path segment `/api/v1` is the major API version and cannot change incompatibly inside `v1`. Additive changes (new optional response fields, new routes, new error envelope fields) are allowed within `v1`. Removing/renaming fields, changing types, changing idempotency semantics or changing status codes incompatibly requires a new major path version (or an accepted ADR) and an updated `api/openapi.yaml` with a matching release version. `info.version` in `api/openapi.yaml` tracks the application release version and must match `rust-api/Cargo.toml` for tagged releases.
- **Request correlation:** every HTTP response includes `X-Request-Id`. A client may send a bounded safe `X-Request-Id` (1–128 ASCII alphanumeric characters plus `-`, `_`, `.`, `:`); invalid or missing values are replaced with a generated UUID. The same value is recorded as `trace_id` in JSON error bodies and in structured request logs. Clients should include their request id when reporting failures.
- **Error envelope:** error responses are JSON objects with `type` (`about:blank`), `title`, `status` (matching the HTTP status), stable `code` (for example `INVALID_REQUEST`, `UNAUTHENTICATED`, `PERMISSION_DENIED`, `CONFLICT`, `SERVICE_UNAVAILABLE`), optional human-readable `detail`, and `trace_id`. The envelope was adopted additively: existing `detail` strings are preserved, and `web/` plus the PHP client continue to read `detail`. New clients should branch on `code`/`status`, not parse `detail`.
- **Health identity:** `/health/live` (process liveness, no database access), `/health/startup` (process initialized and serving HTTP, no database access) and `/health/ready` (bounded PostgreSQL `SELECT 1`; `503` with a `not_ready` health payload when unavailable) include `status`, `version` and non-secret `revision` (`ARIMA_BUILD_REVISION`, or `unknown` when unset). `/metrics` is a Prometheus text exposition endpoint for internal cluster scraping only; it exposes aggregate/build/pool/readiness metrics and must never be publicly routed or treated as business data. The runtime role cannot execute worker-only outbox functions, so API metrics do not query `arima_outbox_metrics()`.
- **Logging:** services emit structured JSON logs by default (`ARIMA_LOG_FORMAT=text` selects developer text output). Request logs contain request id, method, matched endpoint class, status and duration; authorization headers, request/response bodies, credentials and tenant business payloads are not logged.
- **Partial updates:** current mutation endpoints are full create/state-transition operations and do not implement `PATCH`/`PUT` partial-update semantics. A future partial update must use explicit field-presence rules, optimistic concurrency or version checks, idempotency, and audit evidence; until then clients must send the complete documented request object. This is a dated deferral for v0.1.0, not an implicit merge-patch contract.
- **Idempotency retention:** idempotency records are durable for at least the replay window defined by the retention policy. Pruning is an operator-only bounded batch function after the retention window (minimum 30 days, default policy target 30 days pending finance/operations sign-off) and never inside active replay guarantees; AI-run-linked idempotency records are retained with immutable run history. Clients should not reuse keys across retention boundaries and must only retry the same logical request.

## Request correlation and operator flow

Every HTTP response includes `X-Request-Id`. A client may send a bounded safe
`X-Request-Id` (1–128 ASCII alphanumeric characters plus `-`, `_`, `.`, `:`);
invalid or missing values are replaced with a server-generated UUID. The same
value is recorded as `trace_id` in JSON error bodies and in structured request
logs, so an operator can correlate a client-reported failure with the exact log
record:

1. Client includes `X-Request-Id` on the request (or lets the service generate one).
2. The request-id middleware normalizes the value and echoes `X-Request-Id` on every response.
3. On error, the error envelope binds `trace_id` to the same request id (`X-Request-Id` is declared as a formal response header parameter on the `ErrorResponse` component in `api/openapi.yaml`).
4. Structured request logs emit `request_id`, `method`, `endpoint`, `status` and `duration_ms` for every request.
5. Operator support looks up the log record by `trace_id`/`request_id` to reproduce the failure path without inspecting request or response bodies.

Correlation identifiers are the only request-derived data in logs. Tenant and
subject identifiers are intentionally excluded from request logs (AC3): the
request-id middleware runs before authentication, so no tenant context or
authenticated subject exists when the request log record is emitted, and
logging them on every request would expose business/PII identifiers. Tenant and
subject correlation instead flows through the audit trail and the
transaction-scoped tenant context. The request-log field set is limited to
`request_id`, `method`, `endpoint`, `status` and `duration_ms`; authorization
headers, request/response bodies, credentials and tenant business payloads are
not logged (see the "Logging" bullet above).

## PHP integration client

A thin Composer client is available at [`integrations/php-client`](../../../integrations/php-client/README.md).
It forwards the user's OIDC access token to Rust and preserves the route paths
listed in this contract. It does not connect directly to PostgreSQL or the identity provider,
implement ERP business rules, or retry mutations automatically. HTTPS is
required except for loopback development URLs. See its README for installation,
configuration, typed errors, idempotency requirements and unit tests.

## Procurement — implemented source, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET | `/api/v1/procurement/suppliers` | `procurement.suppliers.read` |
| POST | `/api/v1/procurement/suppliers` | `procurement.suppliers.create` |
| GET | `/api/v1/procurement/purchase-orders` | `procurement.purchase_orders.read` |
| GET | `/api/v1/procurement/purchase-orders/{id}` | `procurement.purchase_orders.read` |
| POST | `/api/v1/procurement/purchase-orders` | `procurement.purchase_orders.create` |
| POST | `/api/v1/procurement/purchase-orders/{id}/approve` | `procurement.purchase_orders.approve` |
| GET | `/api/v1/procurement/goods-receipts` | `procurement.goods_receipts.read` |
| POST | `/api/v1/procurement/goods-receipts` | `procurement.goods_receipts.post` |
| GET | `/api/v1/procurement/returns` | `procurement.returns.read` |
| POST | `/api/v1/procurement/returns` | `procurement.returns.create` |
| POST | `/api/v1/procurement/returns/{id}/post` | `procurement.returns.create` |

Purchase orders are created in DRAFT and require explicit approval before receiving. Receipt posting locks the purchase order and its lines, rejects over-receipt, writes an immutable goods-receipt record, inserts inventory stock movements, updates received quantities and commits the audit/idempotency records in one PostgreSQL transaction. Stock balances remain maintained by the existing database trigger.

Receipt corrections are not destructive edits. Purchase returns are created against posted goods receipts and their original receipt lines; posting locks the source documents, caps cumulative returned quantity at the received quantity, and issues stock from the original receipt warehouse in the same audited transaction. Browser return entry currently submits one source line at a time.

The `/app/` browser workspace includes authenticated screens for the implemented workflows. Access tokens are held in page memory only; users must reconnect after reload. Inventory item and warehouse selectors use tenant-scoped read endpoints. The Overview dashboard composes tenant-scoped read endpoints for orders, invoices, stock balances and financial reports with explicit loading, empty and permission/error states; failed calls never substitute demo figures.


## Customer, sales and fulfillment — implemented source, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET | `/api/v1/crm/customers` | `crm.customers.read` |
| POST | `/api/v1/crm/customers` | `crm.customers.create` |
| GET | `/api/v1/sales/orders` | `sales.orders.read` |
| POST | `/api/v1/sales/orders` | `sales.orders.create` |
| POST | `/api/v1/sales/orders/{id}/confirm` | `sales.orders.confirm` |
| GET | `/api/v1/fulfillment/shipments` | `fulfillment.shipments.read` |
| POST | `/api/v1/fulfillment/shipments` | `fulfillment.shipments.create` |
| POST | `/api/v1/fulfillment/shipments/{id}/post` | `fulfillment.shipments.create` |
| GET | `/api/v1/sales/returns` | `sales.returns.read` |
| POST | `/api/v1/sales/returns` | `sales.returns.create` |
| POST | `/api/v1/sales/returns/{id}/post` | `sales.returns.create` |

The browser Sales & Fulfillment screen supports customer registration, single-line sales-order creation, explicit confirmation, draft shipment creation and shipment posting. The sales-order read response includes each line's ordered, posted-shipped and remaining quantities, represented as decimal strings. Shipment posting is the inventory-affecting step: the Rust transaction rechecks the confirmed order, remaining line quantity and stock availability before writing outbound stock movements, audit and idempotency records. The UI does not calculate financial totals or claim revenue recognition; invoice creation/posting and payment allocation remain separate finance workflows. The browser currently submits one order line and one shipment line at a time, while the APIs accept multiple lines. Sales returns are created against posted shipment lines; posting enforces cumulative return quantity not exceeding the shipped quantity and writes an inbound stock movement to the shipment warehouse. The browser currently submits one return line at a time.

## Finance — implemented posting endpoints, qualification pending

| Method | Path | Permission |
|---|---|---|
| GET / POST | `/api/v1/sales/invoices` | `sales.invoices.read` / `sales.invoices.create` |
| POST | `/api/v1/sales/invoices/{invoice_id}/post` | `sales.invoices.post` |
| GET / POST | `/api/v1/finance/supplier-invoices` | `finance.supplier_invoices.read` / `finance.supplier_invoices.create` |
| POST | `/api/v1/finance/supplier-invoices/{invoice_id}/post` | `finance.supplier_invoices.post` |
| GET / POST | `/api/v1/finance/customer-receipts` | `finance.customer_receipts.read` / `finance.customer_receipts.create` |
| POST | `/api/v1/finance/customer-receipts/{receipt_id}/post` | `finance.customer_receipts.post` |
| GET | `/api/v1/finance/customers/{customer_id}/credit-exposure` | `finance.receivables.read` |
| GET | `/api/v1/finance/collections/worklist` | `finance.collections.read` |
| GET / POST | `/api/v1/finance/dunning-levels` | `finance.collections.read` / `finance.collections.configure` |
| POST | `/api/v1/finance/dunning-levels/{level_id}/deactivate` | `finance.collections.configure` |
| GET / POST | `/api/v1/finance/dunning-actions` | `finance.collections.read` / `finance.collections.record` |
| GET / POST | `/api/v1/finance/customer-promises` | `finance.collections.read` / `finance.collections.promises.create` |
| POST | `/api/v1/finance/customer-promises/{promise_id}/resolve` | `finance.collections.promises.resolve` |
| GET / POST | `/api/v1/finance/supplier-payments` | `finance.supplier_payments.read` / `finance.supplier_payments.create` |
| POST | `/api/v1/finance/supplier-payments/{payment_id}/post` | `finance.supplier_payments.post` |
| GET | `/api/v1/accounting/accounts` | `accounting.accounts.read` |
| GET | `/api/v1/accounting/periods` | `accounting.periods.read` |
| GET | `/api/v1/treasury/bank-accounts` | `treasury.bank_accounts.read` |

Invoice posting requires an open accounting period containing the effective date and compatible active ledger account types. The API creates and posts a balanced journal and transitions the invoice in one tenant-scoped transaction. Settlement posting requires an active mapped bank account, compatible control account, open period, posted invoices for the same party/currency, allocations summing exactly to the settlement amount, and no allocation beyond outstanding invoice balances. Journal, allocation, document status, audit and idempotency commit together. The current browser settlement form exposes one invoice allocation per submission; the API accepts multiple allocations. Finance posting and settlement remain unqualified until PostgreSQL integration, concurrency, RLS-negative and subledger-to-GL reconciliation tests pass.

Customer credit control is enforced on sales-order confirmation and on direct (order-unlinked) sales-invoice creation. A positive `credit_limit` on the customer master caps exposure, computed as open DRAFT/POSTED sales invoices net of POSTED receipt allocations plus the uninvoiced remainder of CONFIRMED sales orders in the customer currency; exceeding the limit returns `409`, and a document currency that cannot be evaluated against the limit (including existing foreign-currency exposure) returns `422`. A zero limit disables credit control so existing customers keep their previous behavior. `GET /api/v1/finance/customers/{customer_id}/credit-exposure` reports the limit, exposure, available credit and any foreign-currency documents.

AR collections Phase 1 adds a read-only worklist (`GET /api/v1/finance/collections/worklist?as_of=YYYY-MM-DD`) of POSTED sales invoices with a positive outstanding balance after POSTED receipt allocations effective as of `as_of` and a due date on or before `as_of` (null due dates are treated as `as_of`). Rows include exact-decimal outstanding, days overdue, aging bucket, the highest active configured dunning level met by days overdue, the latest dunning action and the open promise, ordered by days overdue descending then invoice number. Dunning levels can be created and deactivated (never deleted or redefined); dunning actions are append-only and require a POSTED invoice, positive outstanding balance at `occurred_on`, an active level and met days-overdue threshold; customer promises require a POSTED invoice, positive outstanding balance at current date, amount within outstanding, a non-past `promised_on`, and at most one open promise per invoice. Promises resolve once from OPEN to KEPT, BROKEN or CANCELLED. Every mutation requires `Idempotency-Key`, is tenant-scoped, audited in the same transaction and immutable history is enforced by PostgreSQL guards and runtime ACL revokes. Automated dunning runs/notifications and write-off or credit-limit-change approval workflows remain future slices.

## Existing accounting endpoints

| Method | Path |
|---|---|
| POST / GET | `/api/v1/accounting/accounts` |
| POST / GET | `/api/v1/accounting/periods` |
| POST | `/api/v1/accounting/periods/{period_id}/close` |
| POST | `/api/v1/accounting/journals` |
| POST | `/api/v1/accounting/journals/{journal_id}/post` |
| GET | `/api/v1/accounting/journals/{journal_id}` |

## Existing inventory endpoints

| Method | Path |
|---|---|
| POST / GET | `/api/v1/inventory/warehouses` |
| POST / GET | `/api/v1/inventory/items` |
| POST | `/api/v1/inventory/stock/receipts` |
| POST | `/api/v1/inventory/stock/issues` |
| POST | `/api/v1/inventory/stock/reservations` |
| POST | `/api/v1/inventory/stock/reservations/{id}/release` |
| POST | `/api/v1/inventory/stock/reservations/{id}/consume` |
| GET | `/api/v1/inventory/stock/balances` |
| GET | `/api/v1/inventory/stock/movements` |
| GET | `/api/v1/inventory/stock/reconciliation` |


`GET /inventory/stock/reconciliation` compares each tenant stock balance projection against the immutable movement ledger and active reservation records. It is read-only: it reports `RECONCILED` or `DRIFT_DETECTED` with exact decimal-string differences. It does not repair balances; corrections must use an approved, audited stock-adjustment workflow after the discrepancy is investigated.

## Integration boundaries

PostgreSQL owns business and financial truth. Redis may support bounded cache, rate limits or coordination but must never own idempotency, stock, orders, receipts or ledger truth. OIDC Auth is an external identity provider; local tenant/user/role mapping and PostgreSQL RLS remain authoritative for ERP authorization. Cross-domain events must use a transactional outbox before asynchronous delivery. Do not introduce a broker or microservice split without measured need.

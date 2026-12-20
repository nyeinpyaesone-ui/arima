# ARIMA v0.1.0 browser preview

The dependency-free HTML/CSS/JavaScript preview is embedded and served by the Rust/Axum API at `/app/`. This keeps the readiness probe same-origin and avoids opening permissive CORS access.

## Run

From the repository root, start the Rust API against a qualified local PostgreSQL database:

```bash
PORT=10000 RUST_DATABASE_URL="$RUST_DATABASE_URL" \
  cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

Open `http://localhost:10000/app/`. The page probes the same API's `GET /health/ready` endpoint.

## Boundaries

- The Overview screen uses the same in-memory OIDC session to compose read-only tenant metrics, recent transactions and inventory alerts from existing sales, procurement, inventory and financial read endpoints. Each endpoint loads independently with explicit loading, empty and permission/error states; failed calls never fall back to demo figures. Low-stock evaluation uses exact decimal string arithmetic against reorder and safety thresholds. Sidebar workspace/account labels and the greeting remain static preview placeholders.
- The Procurement screen connects to the Rust API using a user-supplied OIDC access token held in page memory only. It supports supplier creation, single-line purchase-order creation, approval, single-line goods receipt posting, and purchase returns against posted goods-receipt lines. Return posting issues stock from the originating receipt warehouse and enforces the remaining received quantity.
- The Sales & Fulfillment screen uses the same in-memory OIDC session. It supports customer registration, single-line sales-order creation and confirmation, draft shipment creation and shipment posting. It also supports draft sales returns against posted shipment lines and return posting; the API caps returns at the unreturned source quantity and commits the inbound stock movement atomically.
- The Finance screen uses the same in-memory OIDC session and reads tenant-scoped invoices, receipts, payments, chart-of-account records and accounting periods. It creates idempotent DRAFT invoices and settlement documents, posts invoices through the existing validated invoice-posting endpoints, and posts receipts/payments with one invoice allocation per submission. The API enforces tenant scope, source status, open-period dates, compatible account types, exact settlement allocation totals, outstanding invoice balances, balanced journals, idempotency and audit in PostgreSQL transactions. Active tenant bank accounts are loaded through the treasury read endpoint; currency compatibility is revalidated by the posting transaction.
- The Treasury screen uses the same in-memory OIDC session to create tenant bank accounts, map active bank accounts to active tenant-local ASSET ledger accounts, import bank statement lines with unique references and complete statement-period reconciliations. Reconciliation submits one or more statement-to-journal-line matches and requires the API to verify every statement line in the period is matched exactly once, amounts, dates and currencies agree with posted ledger lines, and statement/ledger opening and closing balances reconcile. All treasury writes are tenant-scoped, permission-checked, idempotent and audited; failed reconciliation checks roll back atomically.
- The Inventory screen uses the same in-memory OIDC session and reads tenant-scoped items, warehouses, stock balances, stock movements, stock adjustments and stock transfers. It creates items and warehouses, saves single-line DRAFT stock adjustments and transfers, and posts eligible drafts through the stock adjustment/transfer posting endpoints. Posting commits stock movements atomically in PostgreSQL and rejects inactive references or insufficient source stock.
- The POS screen uses the same in-memory OIDC session to manage registers, open and close cashier sessions, record cash movements, create single-line POS sale drafts and complete draft sales with cash tenders. Accepting a fully covering cash tender completes the sale and issues stock from the register warehouse atomically; non-cash tenders remain disabled by the API until verified provider settlement exists.
- The Manufacturing screen uses the same in-memory OIDC session to list and create draft bills of material with a component line, activate eligible BOMs, list and create production work orders against active BOMs, and release PLANNED work orders. The API enforces active tenant item references, BOM cycle prevention, audit and outbox events in the same transaction.
- The People screen uses the same in-memory OIDC session to list and create employees and record attendance entries for active employees with UTC timestamps. The API enforces tenant scope, active-employee rules, idempotency, audit and outbox events.
- The Customers screen uses the same in-memory OIDC session to list the tenant customer directory and register idempotent customers through the tenant-scoped CRM endpoints.
- The Integrations screen uses the same in-memory OIDC session to read the oldest 100 unpublished tenant outbox events, including event type, aggregate reference, occurrence, delivery attempts, last error and JSON payload preview. It is read-only and requires `integrations.outbox.read`; delivery, retries and dead-letter replay remain worker or operator responsibilities.
- The Reports screen uses the same in-memory OIDC session to run read-only trial balance, income statement, balance sheet, receivables aging, payables aging and posting-integrity checks from posted PostgreSQL records, with optional as-of/from dates. It does not post, close periods or modify financial data.
- The Settings screen uses the same in-memory OIDC session to inspect the authenticated user, tenant and effective permissions from `/api/v1/me`, list and create tenant branches and units of measure, assign active warehouses to branches, and define item UOM conversions. All writes are idempotent, permission-checked and audited by the Rust API.
- Connected Procurement, Sales & Fulfillment, POS, Finance, Treasury, Inventory, Manufacturing, People, Customers and Settings screens submit business writes, while Overview, Integrations and Reports are read-only. Business figures are not populated from demo fixtures.
- The readiness badge checks the Rust API and its PostgreSQL connection only; it does not imply tenant authentication or business workflow qualification.
- The browser does not persist access tokens in local/session storage or cookies. A production-grade login/session flow is still required before broad end-user rollout.
- The frontend uses vanilla HTML/CSS/JavaScript; no Node build toolchain or third-party frontend runtime is required.

## Next integration gates

1. Publish versioned OpenAPI contracts for approved read endpoints.
2. Add OIDC login and secure session/token handling; never embed service-role credentials in browser code.
3. Introduce dedicated typed dashboard read contracts if composing granular read endpoints becomes too chatty for production use.
4. Extract shared typed API client helpers while retaining explicit loading/empty/error states across all screens.
5. Add browser E2E coverage against disposable PostgreSQL and test tenants.
6. Qualify existing writes with tenant-isolation, idempotency/retry, audit and domain transaction integration tests before enabling broader end-user use.
7. Qualify finance posting and settlement allocation with PostgreSQL tests for account-type constraints, source traceability, partial/full settlement, over-allocation, duplicate retry, cross-tenant rejection, period closure, journal balance and subledger-to-GL reconciliation.

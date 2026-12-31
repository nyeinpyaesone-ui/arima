# ARIMA v0.2.0 browser preview

The dependency-free HTML/CSS/JavaScript preview is embedded and served by the Rust/Axum API at `/app/`. This keeps the readiness probe same-origin and avoids opening permissive CORS access.

For deployed environments, `web/Dockerfile` packages the same static assets in a separate nginx container (ADR-017). It serves `/app/` and reverse-proxies `/api/`, `/health/` and `/app/config.json` to `ARIMA_API_UPSTREAM` so browser calls remain same-origin. Container health is exposed on `/healthz`; the local embedded preview remains available for development.

## Run

From the repository root, start the Rust API against a qualified local PostgreSQL database:

```bash
PORT=10000 RUST_DATABASE_URL="$RUST_DATABASE_URL" \
  cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

Open `http://localhost:10000/app/`. The page probes the same API's `GET /health/ready` endpoint.

## Browser sign-in (OIDC Authorization Code + PKCE)

Sign-in buttons (topbar and each connect panel) appear only when the API exposes a public OIDC configuration at the same-origin `GET /app/config.json`: `{issuer, client_id}`. The issuer comes from `ARIMA_OIDC_ISSUER`; `client_id` comes from `ARIMA_OIDC_CLIENT_ID`. Both values are public and are the only values that endpoint returns. When either is unset they are null, the buttons stay hidden, and the existing paste-token connection below remains the fallback, unchanged.

When enabled, **Sign in** runs a dependency-free Authorization Code + PKCE flow:

1. Fetches `{issuer}/.well-known/openid-configuration` at runtime and uses its `authorization_endpoint` / `token_endpoint` (HTTPS, or loopback HTTP for local providers).
2. Generates `state` and the PKCE verifier with `crypto.getRandomValues`, derives the S256 challenge with `crypto.subtle.digest`, and redirects a popup to the authorization endpoint with `response_type=code`, `scope=openid`, `client_id`, `state`, and `code_challenge_method=S256`.
3. The verifier and state are kept **in page memory only** in the opener tab (module variables — never local/session storage or cookies). The popup keeps that tab alive across the provider round-trip; when the popup returns to this origin the opener verifies `state`, exchanges the code with `code_verifier` at the token endpoint, and clears the verifier. A callback page load with no waiting opener fails closed with a generic message and strips the provider response from the URL.
4. On success the access token enters the one shared in-memory session used by all connected screens, is verified against `GET /api/v1/me`, and is sent only as a bearer token to this origin. It is never displayed. Sign out / Disconnect clears the in-memory token, every token input, the auth-state labels, and loaded tenant rows.

Provider setup required: register this preview as a **public client** (PKCE-capable, **no client secret** — never put a secret in `ARIMA_OIDC_CLIENT_ID` or browser code) and register the exact redirect URI `{origin}/app/` (for example `https://your-host.example/app/`). Tenant and permissions are always derived server-side from the verified token; the browser never chooses or overrides tenant context. Failures show one generic message; codes/tokens are not logged or written into the DOM. Because nothing is persisted, reloading the page requires signing in (or pasting a token) again; silent renewal is not implemented in this preview.

## Boundaries

- The Overview screen uses the same in-memory OIDC session to compose read-only tenant metrics, recent transactions and inventory alerts from existing sales, procurement, inventory and financial read endpoints. Each endpoint loads independently with explicit loading, empty and permission/error states; failed calls never fall back to demo figures. Low-stock evaluation uses exact decimal string arithmetic against reorder and safety thresholds. Sidebar workspace/account labels and the greeting remain static preview placeholders.
- The Procurement screen connects to the Rust API through the shared in-memory OIDC session (PKCE sign-in above, or a pasted access token held in page memory only). It supports supplier creation, single-line purchase-order creation, approval, single-line goods receipt posting, and purchase returns against posted goods-receipt lines. Return posting issues stock from the originating receipt warehouse and enforces the remaining received quantity.
- The Sales & Fulfillment screen uses the same in-memory OIDC session. It supports customer registration, single-line sales-order creation and confirmation, draft shipment creation and shipment posting. It also supports draft sales returns against posted shipment lines and return posting; the API caps returns at the unreturned source quantity and commits the inbound stock movement atomically.
- The Finance screen uses the same in-memory OIDC session and reads tenant-scoped invoices, receipts, payments, chart-of-account records and accounting periods. It creates idempotent DRAFT invoices and settlement documents, posts invoices through the existing validated invoice-posting endpoints, and posts receipts/payments with one invoice allocation per submission. The API enforces tenant scope, source status, open-period dates, compatible account types, exact settlement allocation totals, outstanding invoice balances, balanced journals, idempotency and audit in PostgreSQL transactions. Active tenant bank accounts are loaded through the treasury read endpoint; currency compatibility is revalidated by the posting transaction.
- The Treasury screen uses the same in-memory OIDC session to create tenant bank accounts, map active bank accounts to active tenant-local ASSET ledger accounts, import bank statement lines with unique references and complete statement-period reconciliations. Reconciliation submits one or more statement-to-journal-line matches and requires the API to verify every statement line in the period is matched exactly once, amounts, dates and currencies agree with posted ledger lines, and statement/ledger opening and closing balances reconcile. All treasury writes are tenant-scoped, permission-checked, idempotent and audited; failed reconciliation checks roll back atomically.
- The Inventory screen uses the same in-memory OIDC session and reads tenant-scoped items, warehouses, stock balances, stock movements, stock adjustments and stock transfers. It creates items and warehouses, saves single-line DRAFT stock adjustments and transfers, and posts eligible drafts through the stock adjustment/transfer posting endpoints. Posting commits stock movements atomically in PostgreSQL and rejects inactive references or insufficient source stock.
- The POS screen uses the same in-memory OIDC session to manage registers, open and close cashier sessions, record cash movements, create single-line POS sale drafts and complete draft sales with cash tenders. Accepting a fully covering cash tender completes the sale and issues stock from the register warehouse atomically; non-cash tenders remain disabled by the API until verified provider settlement exists.
- The Manufacturing screen uses the same in-memory OIDC session to list and create draft bills of material with a component line, activate eligible BOMs, list and create production work orders against active BOMs, and release PLANNED work orders. It also records production runs against released/in-progress work orders and appends machine status events. The API enforces active tenant item references, BOM cycle prevention, exact decimal quantities, audit and outbox events in the same transaction.
- The People screen uses the same in-memory OIDC session to list and create employees, record attendance entries for active employees with UTC timestamps, and view/create tenant departments with optional parent departments. The API enforces tenant scope, active-employee rules, idempotency, audit and outbox events.
- The Customers screen uses the same in-memory OIDC session to list the tenant customer directory, register idempotent customers, and manage the CRM pipeline: leads, contacts, opportunities with exact decimal values and campaigns. The API enforces tenant scope, permission checks, date/stage rules, idempotency, audit and outbox events.
- The Integrations screen uses the same in-memory OIDC session to read the oldest 100 unpublished tenant outbox events, including event type, aggregate reference, occurrence, delivery attempts, last error and JSON payload preview. It is read-only and requires `integrations.outbox.read`; delivery, retries and dead-letter replay remain worker or operator responsibilities.
- The Reports screen uses the same in-memory OIDC session to run read-only trial balance, income statement, balance sheet, receivables aging, payables aging and posting-integrity checks from posted PostgreSQL records, with optional as-of/from dates. It does not post, close periods or modify financial data.
- The Settings screen uses the same in-memory OIDC session to inspect the authenticated user, tenant and effective permissions from `/api/v1/me`, list and create tenant branches and units of measure, assign active warehouses to branches, and define item UOM conversions. All writes are idempotent, permission-checked and audited by the Rust API.
- Connected Procurement, Sales & Fulfillment, POS, Finance, Treasury, Inventory, Manufacturing, People, Customers and Settings screens submit business writes, while Overview, Integrations and Reports are read-only. Business figures are not populated from demo fixtures.
- The readiness badge checks the Rust API and its PostgreSQL connection only; it does not imply tenant authentication or business workflow qualification.
- The browser does not persist access tokens in local/session storage or cookies; PKCE sign-in keeps the token and verifier in page memory only, so a reload requires signing in again. Silent renewal/session persistence is not implemented in this preview.
- The frontend uses vanilla HTML/CSS/JavaScript; no Node build toolchain or third-party frontend runtime is required.

## Next integration gates

1. Publish versioned OpenAPI contracts for approved read endpoints.
2. Decide on silent renewal/session persistence for the memory-only OIDC session; never embed service-role credentials or client secrets in browser code.
3. Introduce dedicated typed dashboard read contracts if composing granular read endpoints becomes too chatty for production use.
4. Extract shared typed API client helpers while retaining explicit loading/empty/error states across all screens.
5. Add browser E2E coverage against disposable PostgreSQL and test tenants.
6. Qualify existing writes with tenant-isolation, idempotency/retry, audit and domain transaction integration tests before enabling broader end-user use.
7. Qualify finance posting and settlement allocation with PostgreSQL tests for account-type constraints, source traceability, partial/full settlement, over-allocation, duplicate retry, cross-tenant rejection, period closure, journal balance and subledger-to-GL reconciliation.

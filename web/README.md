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

- The overview dashboard figures, transaction rows, inventory alerts and account labels remain static demonstration fixtures.
- The Procurement screen connects to the Rust API using a user-supplied OIDC access token held in page memory only. It supports supplier creation, single-line purchase-order creation, approval, and single-line goods receipt posting.
- The Sales & Fulfillment screen uses the same in-memory OIDC session. It supports customer registration, single-line sales-order creation and confirmation, draft shipment creation, and shipment posting. Shipment posting issues stock only after the API verifies order state, remaining quantities, warehouse and stock availability.
- The Finance screen uses the same in-memory OIDC session and reads tenant-scoped sales invoices, supplier invoices, customer receipts and supplier payments. It can create idempotent DRAFT sales/supplier invoices and customer receipt/supplier payment documents through existing Rust APIs. Posting and allocation are separate actions and are not exposed by these forms.
- Only the connected Procurement and Sales & Fulfillment screens submit business writes. The overview dashboard and remaining non-workflow screens are still illustrative fixtures.
- The readiness badge checks the Rust API and its PostgreSQL connection only; it does not imply tenant authentication or business workflow qualification.
- The browser does not persist access tokens in local/session storage or cookies. A production-grade login/session flow is still required before broad end-user rollout.
- The frontend uses vanilla HTML/CSS/JavaScript; no Node build toolchain or third-party frontend runtime is required.

## Next integration gates

1. Publish versioned OpenAPI contracts for approved read endpoints.
2. Add OIDC login and secure session/token handling; never embed service-role credentials in browser code.
3. Implement tenant-scoped read APIs for dashboard metrics, orders, inventory and receivables.
4. Replace remaining demo fixtures with typed API clients and explicit loading/empty/error states.
5. Add browser E2E coverage against disposable PostgreSQL and test tenants.
6. Qualify existing writes with tenant-isolation, idempotency/retry, audit and domain transaction integration tests before enabling broader end-user use.
7. Complete finance write workflows only after invoice-source-line traceability, account mapping, settlement allocation and subledger-to-GL controls are covered by PostgreSQL integration tests.

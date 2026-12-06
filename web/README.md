# ARIMA v0.1.0 browser preview

This is a dependency-free, static browser UI preview. It is intentionally isolated from authoritative business writes.

## Run

From the repository root:

```bash
python3 -m http.server 4173 --directory web
```

Open `http://localhost:4173`.

Start the Rust API separately with a qualified local PostgreSQL database:

```bash
PORT=10000 RUST_DATABASE_URL="$RUST_DATABASE_URL" \
  cargo run --manifest-path rust-api/Cargo.toml --locked --bin arima-api
```

The page probes `GET http://localhost:10000/health/ready`. Override the API base URL using a query parameter, for example `http://localhost:4173/?api=http://localhost:10000`.

## Boundaries

- All dashboard figures, transaction rows, inventory alerts and account labels are static demonstration fixtures.
- The UI does not create, edit, post, settle or delete ERP records.
- The readiness badge checks the Rust API and its PostgreSQL connection only; it does not imply tenant authentication or business workflow qualification.
- No authentication token is stored by this preview. Do not expose it to real users or production data.
- The frontend is vanilla HTML/CSS/JavaScript to avoid adding a Node toolchain or frontend dependency before the API contract and user workflows are finalized.

## Next integration gates

1. Publish versioned OpenAPI contracts for the approved read endpoints.
2. Add OIDC login and secure session/token handling; never embed service-role credentials in browser code.
3. Implement tenant-scoped read APIs for dashboard metrics, orders, inventory and receivables.
4. Replace demo fixtures with typed API clients and explicit loading/empty/error states.
5. Add browser E2E coverage against disposable PostgreSQL and test tenants.
6. Implement writes only after permission, idempotency, audit, and domain transaction contracts are qualified.

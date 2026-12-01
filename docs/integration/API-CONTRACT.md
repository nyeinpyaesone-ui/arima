# ARIMA API integration contract

## API base and current implementation boundary

- API prefix: `/api/v1`.
- Local Rust API: `http://localhost:8000/api/v1`.
- Rust source now implements `GET /api/v1/me`, root metadata, liveness/readiness, accounting route handlers, and inventory route handlers at the paths listed below.
- The Rust handlers are **not yet qualified**: exact-head cargo formatting, Clippy, compilation, Rust database integration, Python parity, and request/response contract tests have not run successfully. Python/FastAPI remains the reference implementation until these gates pass. Do not cut over a frontend or production runtime based on source presence alone.
- The repository currently has no frontend directory or checked-in frontend client.

## System endpoints

| Method | Path | Purpose |
|---|---|---|
| GET | `/` | Service name/version/status. |
| GET | `/health/live` | Process liveness; does not depend on PostgreSQL. |
| GET | `/health/ready` | Readiness; requires a successful PostgreSQL query. |
| GET | `/api/v1/me` | Authenticated user, tenant and permission codes. |

## Authentication and request conventions

Protected endpoints require `Authorization: Bearer <OIDC access token>`. The token must be issued by the configured HTTPS issuer, target the configured API audience, use an allowed signing algorithm, and contain a valid subject and UUID tenant claim. The API resolves the external issuer/subject mapping to an active local user and tenant, then resolves tenant-scoped permissions.

Every state-changing POST operation in the current parity API requires an `Idempotency-Key` header (8–200 characters). Reuse the same key only for a retry of the same logical request; the server binds the key to a tenant and request hash. A key reused with a different payload must not be treated as a new operation.

Use JSON request/response bodies and UUIDs as strings. Financial and inventory decimal quantities are serialized as strings to avoid JavaScript floating-point loss. The default journal currency is MMK. Do not calculate authoritative totals in the browser.

## Accounting endpoints — Rust source implemented; parity qualification pending

| Method | Path |
|---|---|
| POST | `/api/v1/accounting/accounts` |
| GET | `/api/v1/accounting/accounts` |
| POST | `/api/v1/accounting/periods` |
| GET | `/api/v1/accounting/periods` |
| POST | `/api/v1/accounting/periods/{period_id}/close` |
| POST | `/api/v1/accounting/journals` |
| POST | `/api/v1/accounting/journals/{journal_id}/post` |
| GET | `/api/v1/accounting/journals/{journal_id}` |

## Inventory endpoints — Rust source implemented; parity qualification pending

| Method | Path |
|---|---|
| POST | `/api/v1/inventory/warehouses` |
| GET | `/api/v1/inventory/warehouses` |
| POST | `/api/v1/inventory/items` |
| GET | `/api/v1/inventory/items` |
| POST | `/api/v1/inventory/stock/receipts` |
| POST | `/api/v1/inventory/stock/issues` |
| POST | `/api/v1/inventory/stock/reservations` |
| POST | `/api/v1/inventory/stock/reservations/{reservation_id}/release` |
| POST | `/api/v1/inventory/stock/reservations/{reservation_id}/consume` |
| GET | `/api/v1/inventory/stock/balances` |
| GET | `/api/v1/inventory/stock/movements` |

## Error and consistency expectations

- `401`: missing or invalid bearer token.
- `403`: authenticated principal lacks the required permission.
- `404`: tenant-scoped resource not found.
- `409`: uniqueness, state-transition, stock availability, or idempotency conflict.
- `422`: request validation failure.
- `503`: required auth/database dependency is unavailable or not configured.

Rust finance/inventory source handlers now revalidate tenant identity and granular permissions inside the same PostgreSQL transaction that contains the business mutation, audit event and idempotency result. This implementation is not yet qualified by exact-head compilation or API contract tests. All business writes must execute within one PostgreSQL transaction containing tenant context, permission enforcement, the business mutation, its audit event and idempotency result. PostgreSQL constraints, forced RLS, append-only triggers and stock-maintenance triggers remain authoritative. Redis is not a transaction ledger.

## Frontend wiring when a frontend exists

Set a public `VITE_API_BASE_URL` to the approved API origin plus `/api/v1`. Do not expose secrets through frontend build-time variables. Send OIDC access tokens only in the Authorization header; send Idempotency-Key on every mutation and generate a new key for each new logical operation. Use a same-origin reverse proxy where possible; otherwise allow only the confirmed frontend origin via CORS. No wildcard CORS or speculative frontend service is added in this PR.

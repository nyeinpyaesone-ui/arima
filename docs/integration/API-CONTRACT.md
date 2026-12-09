# ARIMA API integration contract

## API base and current implementation boundary

- API prefix: `/api/v1`.
- Local Rust API: `http://localhost:8000/api/v1`.
- Rust source implements identity, accounting, inventory and the initial procurement workflow.
- Finance, inventory and procurement handlers are not yet qualified until exact-head formatting, Clippy, compilation, PostgreSQL integration, tenant-isolation and API contract tests pass. Python/FastAPI remains the parity reference until those gates pass.
- The repository includes a static browser preview under `web/`, embedded by the Rust API at `/app/`. It uses illustrative demo data and is not an authenticated, tenant-connected ERP client. Functional workflow screens and browser E2E coverage remain pending.

## Authentication and mutation conventions

Protected endpoints require `Authorization: Bearer <OIDC access token>`. The token must pass issuer, audience, signature, expiry, subject and tenant-claim validation. The API resolves the issuer/subject mapping to an active local user and tenant, then checks tenant-scoped permissions.

Every mutation requires an `Idempotency-Key` (8–200 characters). Reuse it only to retry the same logical request. Decimal quantities and prices are strings; PostgreSQL NUMERIC is authoritative. Never use floating-point arithmetic for money or stock quantities.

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

Purchase orders are created in DRAFT and require explicit approval before receiving. Receipt posting locks the purchase order and its lines, rejects over-receipt, writes an immutable goods-receipt record, inserts inventory stock movements, updates received quantities and commits the audit/idempotency records in one PostgreSQL transaction. Stock balances remain maintained by the existing database trigger.

Receipt corrections are not destructive edits. A future supplier-return/reversal workflow is required. Supplier invoice capture, three-way matching, tax handling, landed cost, supplier payments and AP posting are not included in this initial procurement slice.

The `/app/` browser workspace now includes an authenticated procurement screen for supplier creation, purchase-order creation and approval, and goods-receipt posting. It requests purchase-order detail to retrieve line identifiers and exact decimal quantities. Access tokens are held in page memory only; users must reconnect after reload. Inventory item and warehouse selectors use their existing tenant-scoped read endpoints. The dashboard outside procurement remains illustrative demo data. The browser currently supports one purchase-order line and one receipt line per submission; the API supports larger line collections.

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

## Integration boundaries

PostgreSQL owns business and financial truth. Redis may support bounded cache, rate limits or coordination but must never own idempotency, stock, orders, receipts or ledger truth. Supabase Auth is an OIDC identity provider; local tenant/user/role mapping and PostgreSQL RLS remain authoritative for ERP authorization. Cross-domain events must use a transactional outbox before asynchronous delivery. Do not introduce a broker or microservice split without measured need.

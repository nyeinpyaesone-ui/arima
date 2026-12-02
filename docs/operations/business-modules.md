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

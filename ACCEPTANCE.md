# ARIMA — Acceptance criteria (machine-checkable)

Criteria the QA/eval layer can grade against. They are observable and checkable; not every
criterion is implemented on the current baseline — current status lives in `ROADMAP.md` and the
ERP implementation roadmap.

## 0. Core promise (the #1 criterion — required, never optional)
- **Primary path:** Given an authenticated tenant user with the required permissions, when they
  record a stock receipt or issue under a valid `Idempotency-Key`, then stock movements and
  balances change atomically in one PostgreSQL transaction, an audit record is written, a
  replay of the same key returns the same outcome without a second mutation, and no other
  tenant can read or mutate the data.
- **Cross-module path:** Given a confirmed sales order, when a shipment is posted and the sales
  invoice is posted to the ledger, then stock movements, invoice state, balanced journal lines,
  audit event and idempotency result commit atomically or roll back together.

## EARS (Easy Approach to Requirements Syntax)
- **Ubiquitous:** The Rust Core container shall hold all fourteen business modules, API,
  application, domain and database-access code in one modular-monolith binary.
- **Ubiquitous:** The system shall enforce tenant isolation with transaction-local tenant
  context and forced PostgreSQL RLS on every tenant-owned table.
- **Ubiquitous:** The system shall represent money, rates and stock quantities as exact
  PostgreSQL `NUMERIC`/decimal strings and shall never use binary floating point for them.
- **Event:** When an authenticated client sends a mutating request with an `Idempotency-Key`,
  the system shall claim the key transactionally and return the original response on replay,
  rejecting a conflicting body with an idempotency conflict.
- **Event:** When a business transaction emits an integration event, the system shall write
  the event to `integration_outbox` in the same transaction and the separate outbox worker
  shall deliver it at least once with retry and dead-letter handling.
- **Event:** When a recorded outbox event is emitted using the versioned registry, the system
  shall use its canonical `.v1` event type while still resolving legacy unversioned names as
  read-only aliases with no dual emit.
- **State:** While a module needs another module's data to change in the same transaction, it
  shall call the owning module's application interface or emit a domain event rather than
  writing the other module's tables directly.
- **Unwanted:** If a token is missing, expired, has a wrong issuer/audience/signature, or lacks
  the required permission, then the system shall reject with 401/403 and make no business mutation.
- **Unwanted:** If a posted journal, posted invoice/document, stock movement or audit row is
  targeted for destructive edit or delete, then the database shall reject the change.
- **Unwanted:** If a request would exceed available stock, over-ship/over-return beyond posted
  source quantity, or unbalance a journal, then the transaction shall roll back with no partial
  state, audit or idempotency completion.
- **Optional:** Where a browser client is served by the frontend container, it shall serve
  `web/` at `/app/`, proxy `/api/`, `/health/` and `/app/config.json` same-origin to
  `ARIMA_API_UPSTREAM`, redirect `/` to `/app/`, and expose `/healthz`.
- **Optional:** Where an AI agent run is requested, the system shall return proposal-only
  results with server-assigned provenance and allow only the allowlisted read-only tool.

## Given-When-Then (for flows)
```
Given two tenants each with users and business data
When a user of tenant A calls a tenant-scoped endpoint
Then only tenant A rows are visible and tenant B rows cannot be read or modified
```

```
Given a valid user and an open accounting period with mapped accounts
When the client posts a balanced sales invoice journal with a fresh Idempotency-Key
Then the journal is posted once, audit and idempotency result commit with it, and replay returns the same response
```

```
Given a POS register with an open session and assigned warehouse
When accepted tenders exactly equal a draft sale total and stock is sufficient
Then the sale completes and issues stock atomically; if stock is insufficient nothing commits
```

```
Given an outbox event that fails delivery to a webhook receiver
When the worker exhausts retry policy
Then the event is dead-lettered and an authorized operator can replay it with an audit trail
```

## Rules
- Every criterion is observable through API responses, database state, CI checks or container probes.
- Unwanted/error cases are part of the bar; happy-path-only evidence does not pass QA.
- Qualification evidence must come from an executed, non-skipped exact-head run; static or
  template checks do not substitute for database-backed integration tests.

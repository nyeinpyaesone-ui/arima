# arima — Acceptance criteria (machine-checkable)

Write criteria the QA/eval layer can grade against — not prose. Two accepted forms:

## 0. Core promise (the #1 criterion — required, never optional)
The single thing the product promises the user must actually work end-to-end. State it as a
checkable path and keep it at the top:
- **Primary path:** Given an authenticated user in tenant A, when they create a posted sales invoice, then the invoice is visible in their AR aging report, an audit event is recorded, and tenant B cannot see it — e.g. "when they click Post Invoice, the invoice is actually posted and tenant-isolated", not "a link opens". If the positioning/metric implies an action, that action is here and is **required** (QA fails the gate if it's missing or fake).

## EARS (Easy Approach to Requirements Syntax)
One of these shapes per requirement:
- **Ubiquitous:** The `<system>` shall `<response>`.
- **Event:** When `<trigger>`, the `<system>` shall `<response>`.
- **State:** While `<state>`, the `<system>` shall `<response>`.
- **Unwanted:** If `<condition>`, then the `<system>` shall `<response>`.
- **Optional:** Where `<feature>`, the `<system>` shall `<response>`.

Examples:
- When a scan request exceeds the plan's daily quota, the API shall return HTTP 429.
- If the uploaded file is larger than 10 MB, then the system shall reject it with a clear error.

## Given-When-Then (for flows)
```
Given <context/precondition>
When <action>
Then <observable, checkable outcome>
```
Example:
```
Given an authenticated user in tenant A with sales.invoices.create permission
When they POST /api/v1/sales/invoices with valid payload and Idempotency-Key
Then response is 201 Created with invoice_id
And invoice appears in GET /api/v1/finance/reports/receivables-aging for tenant A
And audit_events contains a row with actor_id = user, action = "sales_invoice.create"
And tenant B cannot see the invoice in any query
```

## Tenant isolation (cross-tenant negative cases)
```
Given tenant A and tenant B both have suppliers
When tenant A queries suppliers via AI tool (arima_ai_read role)
Then only tenant A's suppliers are returned
And tenant B's suppliers are never visible
```

```
Given a request with valid token for tenant A
When the handler attempts to SET app.tenant_id to tenant B's ID
Then the RLS policy blocks access to tenant B's data
And the query returns zero rows for tenant B's tables
```

## Idempotency
```
Given an idempotent mutation endpoint (POST with Idempotency-Key)
When the same Idempotency-Key is used twice with identical payload
Then the second request returns the same response as the first
And no duplicate records are created
```

```
Given an idempotent mutation endpoint
When the same Idempotency-Key is used twice with DIFFERENT payload
Then the second request returns 409 Conflict
```

## Outbox delivery
```
Given an outbox event inserted in a transaction
When the outbox worker picks up the event
Then it delivers to the webhook URL with X-Arima-Delivery-Token (HS256 JWT)
And marks the event published_at on success
And on HTTP 5xx, increments attempts and schedules retry with exponential backoff
```

```
Given an outbox event that exceeds max retries
When the worker processes it
Then it marks the event dead_lettered_at
And the event is available for operator replay via arima_requeue_outbox_dead_letter
```

## AI tool boundary
```
Given the arima_ai_read role with tenant context set
When it executes SELECT id, code, name, is_active FROM suppliers
Then the query succeeds and returns only permitted columns
```

```
Given the arima_ai_read role
When it attempts to SELECT email FROM suppliers
Then the query fails with permission denied
```

```
Given the arima_ai_read role
When it attempts to INSERT/UPDATE/DELETE on any table
Then the query fails with permission denied
```

## Financial invariants
```
Given posted journal entries in a currency
When trial balance is computed as of any date
Then total debits = total credits per currency
And no account has both debit_balance and credit_balance > 0
```

```
Given a stock movement posted
When stock_balances is queried
Then quantity_on_hand = SUM(receipts) - SUM(issues) + SUM(adjustments)
And stock_balances never goes negative without explicit allowance
```

## Rules
- Every criterion must be **observable and checkable** (a test/eval can pass or fail it).
- Cover the unwanted/error cases, not just the happy path (feeds the adversarial QA pass).
- These criteria are the bar the phase-4 QA gate grades against — keep them current.
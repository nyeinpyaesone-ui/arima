# Transaction boundaries and consistency model

This document records the transaction and consistency boundaries implemented by the
canonical Rust modular monolith (`rust-api/`) and the outbox worker. It is grounded in the
current handler implementations rather than a proposed target architecture.

## Core rules

1. **PostgreSQL is authoritative.** A single database transaction covers the business row
   changes, tenant context, permission re-check against the pre-verified principal, idempotency
   claim and completion, audit event and (where an integration event applies) the
   `integration_outbox` row.
2. **Tenant context is transaction-local.** Every pooled connection receives
   `SELECT set_config('app.tenant_id', $1, true)` after `pool.begin()`
   (`rust-api/src/domain.rs::set_tenant`, with local `begin` helpers in modules). It is never
   set session-wide, because pooled connections are reused across requests and tenants.
3. **Token verification precedes the transaction; permission checks are pure inside it.**
   `domain::authorize` runs `auth::authenticate` (OIDC signature/claim validation, including any
   JWKS fetch, then a short read-only query to load the principal and role permissions) before
   the handler opens its write transaction. After `begin_tenant`/`set_tenant`, handlers re-check
   the permission against that immutable `Principal` with `domain::authorize_principal` (and match
   the principal's tenant/user where relevant). That check is CPU-only, so a pooled connection is
   never held across network I/O and no token re-verification occurs inside an open transaction.
4. **Idempotency is claimed and completed in the write transaction.** Mutating handlers require
   an `Idempotency-Key` (validated by `domain::require_idempotency_key`), claim it with
   `domain::claim_idempotency_or_replay` (wrapping `domain::claim_idempotency`: key trimmed,
   8–200 bytes, request hash stored, conflicting reuse rejected, replay returned as a stored
   response), perform the mutation, call `domain::complete_idempotency`, then commit. A replay
   returns the stored status/body without repeating side effects. If any write, audit or
   completion fails, the whole transaction rolls back and no partial response is stored.
5. **Audit is mandatory and transactional.** `domain::audit` inserts into `audit_events` using
   the same transaction; a failed audit write fails the business operation. Audit events,
   posted journals, stock movements and outbox rows have immutable or append-only runtime ACLs
   enforced by `scripts/db/verify-runtime-security.sql`.
6. **Outbox rows are written in the source transaction.** ERP extension mutations call the
   `erp_extensions.rs::enqueue_outbox` helper with the active transaction, so an event exists
   if and only if the source mutation commits.
7. **Money and quantities use exact decimals.** Handlers accept decimal strings and bind them
   into `NUMERIC` columns/expressions; there is no binary floating-point arithmetic in ledger
   or stock paths.
8. **No external HTTP call inside a business write transaction.** AI provider calls happen
   after the run-start transaction commits; outbox delivery happens in a separate worker
   process. A database lock or transaction is never held across an outbound network request.

## Operation classes

| Class | Boundary | Current examples |
|---|---|---|
| **Atomic (single transaction)** | Business mutation + tenant-local set + RBAC + idempotency + audit + optional outbox + stock functions, all committed or rolled back together | Finance accounts/periods/journals (`finance.rs`), invoice posting (`invoice_posting.rs`), settlements (`settlement.rs`), treasury (`treasury.rs`), inventory/stock (`inventory.rs`, `stock_ops.rs`), procurement (`procurement/`), commerce/fulfillment (`commerce.rs`, `fulfillment/`), POS (`pos.rs`, `pos_close.rs`), ERP extension mutations (`erp_extensions.rs`), supplier advances (`supplier_advances.rs`) |
| **Outbox-propagated (eventually consistent)** | Source transaction commits the business row and outbox row; the separate outbox worker leases rows, delivers signed HTTP events, and records acknowledgement/failure through granted database functions | `rust-api/src/bin/outbox-worker.rs`; contracts in `docs/software/operations/outbox-worker.md` and `docs/software/integration/webhook-receiver-contract.md` |
| **AI orchestration (multi-transaction)** | Run-start transaction inserts `ai_agent_runs(PROCESSING)` + audit + idempotency claim and commits before the external provider call. Provider output is parsed/validated without authoritative writes, then a finalization transaction stores result/status + audit + idempotency completion | `rust-api/src/ai_agent.rs` (`create_run`, `finalize_run`, `recover_stale_runs`) |
| **Read-only / reporting** | Open transaction, set tenant, re-check permission with `authorize_principal`, run bounded query/report, then end transaction without writes | `finance_integrity.rs`, `finance_reports.rs`, `finance_statement_reports.rs`, list endpoints across modules |
| **Operator maintenance (out-of-band)** | Not an API request path; runs as a controlled operator/admin database principal and is audited or bounded by design | `scripts/operations/requeue-outbox-dead-letter.sh`; `public.arima_prune_idempotency_keys(...)` documented in `docs/software/operations/idempotency-retention.md` |

### Atomic path shape

A typical mutating handler follows this shape (see `finance.rs::create_journal`,
`invoice_posting.rs::post`, `pos_close.rs::close_session`, `fulfillment/returns.rs::post_return`):

```text
authorize(headers, pool, permission)                  -- verify token/JWKS + load principal before tx
tx = pool.begin(); set_tenant(tx, tenant_id)           -- transaction-local tenant
authorize_principal(&principal, permission)            -- pure RBAC re-check inside tx
claim_idempotency_or_replay(tx, tenant, key, request)  -- insert claim or lock replay row
[replay] return stored response; rollback/end tx
lock affected rows with SELECT ... FOR UPDATE
validate domain invariants and decimal equations
apply business writes / call SECURITY DEFINER stock functions
audit(tx, tenant, actor, action, entity, id, data)
[enqueue_outbox(tx, ...)]                              -- when an integration event applies
complete_idempotency(tx, id, status, body)
tx.commit()
```

Rows that participate in financial or stock invariants are locked in a deterministic order
(`FOR UPDATE`) before validation so concurrent postings serialize instead of double-applying
effects. Stock mutations call the narrowly granted `SECURITY DEFINER` functions
`arima_apply_stock_movement` / `arima_apply_stock_reservation`, which keep balance updates and
movement history consistent and preserve tenant-scoped RLS behavior.

### Outbox propagation

1. The source transaction inserts a tenant-scoped `integration_outbox` row (trigger also
   registers the tenant in the private `integration_outbox_tenants` registry).
2. The worker uses its own least-privilege role (`arima_outbox_worker`) and only the granted
   `arima_outbox_*` functions. Direct table access is not granted.
3. Claim creates a lease (`SKIP LOCKED` style bounded batch, max 8 in flight). Delivery is
   **at least once**: if the worker crashes or loses the lease after the receiver commits,
   PostgreSQL redelivers the event. Receivers must deduplicate on `X-Arima-Event-Id` /
   `Idempotency-Key` and verify the short-lived HS256 `X-Arima-Delivery-Token`.
4. Success is only acknowledged on a `2xx` response; retryable failures back off with bounded
   attempts, permanent failures dead-letter immediately, and lease fencing prevents a stale
   worker from acknowledging a requeued row.
5. Dead-letter requeue is an audited, single-row, tenant-scoped operator script, never an API
   route; the runtime role cannot update/delete outbox rows or claim worker leases.

### AI multi-transaction boundary

`ai_agent.rs::create_run` commits before calling the provider so a slow external LLM request
never holds database locks or a transaction open. The boundary is intentionally not a single
transaction:

- **Run-start transaction:** stale-run recovery, tenant/auth, idempotency claim, insert
  `ai_agent_runs` in `PROCESSING`, audit `ai.agent.run.started`, commit.
- **External provider call:** bounded timeout/response size; output is parsed and constrained
  to the read-only operation/tool allowlist (`ai_tools.rs`); model-supplied `provenance` is
  rejected and server-assigned `ai_generated` provenance is persisted.
- **Finalization transaction:** updates the run row and proposals, writes completion audit and
  idempotency response in one transaction. Failure paths finalize with `FAILED` and a stable
  error code; if process death leaves a stale `PROCESSING` run, the next request for that
  tenant recovers it via `recover_stale_runs`.
- **AI tool read/audit boundary:** the supplier-search tool runs its read and `domain::audit`
  write in the same transaction on the main runtime pool. When `ARIMA_DB_AI_URL` is configured
  the read runs on the separate least-privilege `arima_ai` pool (separate transaction); an audit
  write/commit failure on that path is non-fatal, logged as a structured fallback record, and the
  read result is returned rather than misreporting the read as unexecuted.
- **No direct AI writes:** AI tools are read-only queries; business changes still flow through
  the normal authenticated, audited, idempotent write handlers.

### Operator maintenance boundaries

- **Idempotency pruning:** runtime and worker roles have no table `DELETE` on
  `idempotency_keys` and no `EXECUTE` on `public.arima_prune_idempotency_keys(uuid, interval,
  integer)`. The function is `SECURITY DEFINER`, tenant-scoped, requires a retention window
  of at least 30 days, deletes completed rows in a bounded batch (1–1000), skips locked rows
  and excludes AI-run-linked rows. Run it as an approved operator database principal.
- **Dead-letter requeue:** `scripts/operations/requeue-outbox-dead-letter.sh` operates on one
  row within a single tenant transaction, records the operator identity/reason in the audit
  path, and is qualified by `scripts/qualification/test-outbox-dead-letter-requeue.sh`.
  The runtime API role must never expose or execute requeue logic.

## Review checklist for new writes

- [ ] Tenant is set with `set_config(..., true)` inside the transaction.
- [ ] Permission is checked with `domain::authorize_principal` (after pre-transaction
      `domain::authorize` token verification/principal load), never token verification inside an
      open transaction.
- [ ] `Idempotency-Key` is required on mutations and claimed/completed in the same transaction.
- [ ] Business changes, audit row, optional outbox row and idempotency completion commit/rollback
      together.
- [ ] Financial/stock invariants are protected by row locks or database functions; no float is
      used for money or quantities.
- [ ] External calls occur outside the write transaction (AI provider) or in the separate
      outbox worker.
- [ ] Direct writes to append-only or derived tables are not introduced without an explicit
      database-function/ACL change and security verification update.

## Related documents

- [Repository structure and ownership](repository-structure.md)
- [Module and schema decisions](adr/ADR-012-rust-module-layout.md),
  [ADR-013](adr/ADR-013-schema-per-domain.md)
- [Outbox worker](../operations/outbox-worker.md)
- [Idempotency retention](../operations/idempotency-retention.md)
- [AI coordinator boundary and status](../operations/ERP-IMPLEMENTATION-ROADMAP.md)

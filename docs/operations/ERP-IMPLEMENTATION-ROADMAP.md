# ARIMA v0.1.0 — ERP implementation roadmap

This is the maintained v0.1.0 execution sequence. Deliver complete, auditable business workflows in dependency order; a route, schema, module folder or passing unit test alone does not make a capability complete.

## Product and architecture guardrails

- Rust/Axum is the target API; Python/FastAPI remains the compatibility and parity reference until an approved cutover.
- PostgreSQL is the authoritative business and financial store. Keep one Alembic migration lineage; SQLx is the Rust query/transaction layer, not a competing migration history.
- Runtime and worker roles are separate, non-superuser and NOBYPASSRLS. Tenant context is transaction-scoped; audit and idempotency are part of business transactions.
- Redis is optional ephemeral coordination/cache only. It is not the financial ledger, durable queue or source of truth.
- AI/automation must not bypass business policies or participate in authoritative financial commits.
- The AI planner uses a configured provider behind the Rust API; only fixed-schema, tenant-scoped, permission-checked read tools are allowed. Model output remains untrusted and cannot directly execute ERP writes.
- Preserve the existing modular monolith and current production runtime until Rust parity, staging recovery and explicit cutover approval.
- No new infrastructure, branch, CI secret, live migration or production deployment without a demonstrated requirement and authorization.

## Phase 0 — Canonical workspace and platform qualification

- [x] Pin Rust toolchain and commit Cargo.lock.
- [x] Establish Dev Container and isolated PostgreSQL Compose services.
- [x] Separate admin, runtime, migration and outbox-worker database identities.
- [x] Retain Alembic as the only migration authority.
- [ ] Pass exact-head Dev Container bootstrap, Compose validation and Rust/PostgreSQL qualification.
- [ ] Verify all required CI jobs start and finish on the same exact PR head; distinguish skipped, queued, startup-failed and passed states.
- [ ] Complete independent security/domain/accounting review of PR #11.

**Exit gate:** reproducible workspace; clean migration upgrade/downgrade/upgrade; runtime/worker least privilege; Rust fmt, Clippy, build and tests; tenant/RLS and API startup checks; independent approval.

## Phase 1 — Procurement and goods receiving

- [ ] Complete supplier, purchase-order and approval lifecycle.
- [ ] Enforce receiving against the originating purchase order and received quantities.
- [ ] Trace goods receipt lines to inventory movements and source documents.
- [ ] Validate units of measure and conversions; prevent invalid or ambiguous conversions.
- [ ] Add lot/serial and expiry traceability where the business requires it.
- [ ] Cover partial receipts, over-receipts, returns, cancellation and duplicate requests.

**Exit gate:** auditable procure-to-receive trace, tenant isolation, atomic stock posting, concurrency tests and idempotent receiving.

## Phase 2 — Inventory movement controls

- [ ] Enforce one authoritative stock-movement ledger with transactionally maintained balances.
- [ ] Cover receipts, issues, reservations, transfers, adjustments and reversal controls.
- [ ] Prevent overselling/negative stock according to explicit tenant policy and concurrency-safe database rules.
- [ ] Reconcile movement ledger to balance projections; detect and repair drift through an auditable operator workflow.
- [ ] Decide inventory valuation and account mapping before enabling financial inventory postings.

**Exit gate:** movement-to-balance reconciliation, concurrent stock tests, immutable/audited corrections and source-document traceability.

## Phase 3 — Sales, fulfillment and returns

- [ ] Complete customer and sales-order lifecycle, pricing/tax policy and approval boundaries.
- [ ] Cover reservation, picking, packing, shipment, delivery and cancellation.
- [ ] Link sales invoices and receipts to source orders and fulfillment evidence.
- [ ] Implement sales returns, credit notes, restocking and non-restockable disposition.
- [ ] Prevent duplicate shipment, invoice, return and stock reversal operations.

**Exit gate:** order-to-cash and return traceability; inventory, invoice and customer-balance effects commit atomically; idempotency and concurrency tests pass.

## Phase 4 — POS, payments, daily closing and finance reconciliation

- [ ] Complete POS session opening, sales, tender lifecycle, cash movements and shift close.
- [x] Keep manual cashier acceptance restricted to cash; non-cash tenders require verified provider settlement. Verified in `rust-api/src/pos_close.rs`: `manual_acceptance_allowed` permits only `CASH`, and non-cash acceptance returns `409` unless a verified provider settlement exists.
- [ ] Define an auditable cancellation/expiry/retry transition for pending non-cash tenders and their linked DRAFT sales. **Deferred for v0.1.0 by decision on 2026-12-07:** keep session close fail-closed; do not bypass or delete pending payment evidence. Revisit only with an approved policy and Rust path.
- [ ] Implement signed, replay-protected, idempotent provider webhook processing and auditable refund/reversal flows.
- [ ] Reconcile expected versus counted cash and tender totals per session; define variance approval.
- [ ] Complete customer receipts, supplier payments, allocations, AP/AR aging, credit notes and approval controls.
- [ ] Integrate POS sales, tax, payment fees, refunds and inventory COGS into the GL only after account mapping and valuation policy are approved.
- [ ] Enforce balanced journals, posted-document immutability, period close and subledger-to-GL reconciliation.

**Exit gate:** repeat-safe settlement; no client self-attestation; POS-to-cash-to-bank-to-GL reconciliation; balanced postings; auditable close/reopen and reversal controls.

## Phase 5 — Durable integration and recovery

- [x] Persist outbox events in the same PostgreSQL transaction as selected business changes.
- [x] Implement a separate least-privilege Rust worker, tenant-scoped leased claims, fencing tokens, bounded retries, dead-letter state and delivery signing.
- [x] Add worker metrics and disposable-PostgreSQL qualification coverage.
- [ ] Pass exact-head worker/API image builds and worker ACL/recovery tests.
- [ ] Qualify receiver-side idempotency, webhook signature validation, replay protection, crash/restart and multi-worker behavior in isolated staging.
- [ ] Add operational alert thresholds, dead-letter review/requeue controls and incident runbooks.

**Exit gate:** at-least-once delivery with verified downstream deduplication; recoverable leases and dead letters; no Redis dependency for durable delivery. Code presence is not staging qualification.

## Phase 6 — Staging and release qualification

- [ ] Complete OpenAPI/RestAPI/Webhook contract coverage implementation and documented compatibility behavior and Execution tasks.
- [ ] Run end-to-end workflows across procurement, inventory, sales/returns, POS, payment settlement and finance close.
- [ ] Establish production-relevant telemetry, audit review, security tests and load baselines.
- [ ] Provision isolated staging only after the runtime and hosting topology are approved.
- [ ] Rehearse backup/restore, migration rollback or forward-recovery, worker recovery and application rollback.
- [ ] Obtain independent security, domain and accounting approval.
- [ ] Approve production cutover separately; retain the deployment rollback path until acceptance.

**Exit gate:** signed release evidence for exact artifact digests, schema state, security posture, restore results, rollback and operational ownership.

## Scoped AI coordinator addition — proposal-only boundary

The user has explicitly requested a bounded AI coordinator as part of the current implementation continuation. This is not authorization for autonomous ERP posting or a broad multi-agent platform.

- [x] Add a configurable OpenAI-compatible/Ollama provider adapter with bounded timeout, redirect suppression and response-size limit.
- [x] Add tenant-scoped run persistence, RBAC permissions, RLS, audit events and idempotent run creation.
- [x] Restrict generated business proposals to an explicit operation allowlist; mark every proposal `PENDING_REVIEW` and `NOT_EXECUTED`.
- [x] Add one real read-only tool, `procurement.search_suppliers`, guarded by the caller's existing supplier-read permission and tenant context; audit successful and denied tool calls.
- [x] Do not persist raw user prompts; retain a request hash and the tenant-scoped result.
- [ ] Add further read-only ERP context tools one at a time, each with a fixed schema, explicit permission and tenant-scoped SQL/API boundary.
- [ ] Connect approved proposals to existing ERP draft endpoints and existing approval workflows; never let the model call posting, payment, stock mutation or journal APIs directly.
- [ ] Add stale PROCESSING-run/idempotency recovery for process termination.
- [ ] Add disposable-PostgreSQL RLS-negative, idempotency, audit, provider timeout/failure and browser E2E tests.
- [ ] Add operator configuration and secret management for the selected provider/model; do not commit API keys or add a mandatory Ollama service to the production stack.

**Current limitation:** the first implementation can search supplier code/name only. It does not read other ERP records, create ERP drafts, or execute approvals. The configured LLM endpoint is an optional external dependency; the ERP API remains usable when it is unavailable.

## Deferred beyond v0.1.0

Do not block the core business workflow on HCM/payroll, manufacturing/MRP, CRM/campaigns, advanced forecasting, broad AI agents, multi-region, microservices, Kubernetes, a message broker or a frontend stack that is not present in this repository. Revisit only through a scoped requirement and architecture decision after the v0.1.0 release gates.

## Acceptance checklist for each business slice

1. Documented business policy and state transitions.
2. Tenant-scoped schema, constraints, indexes, RLS and least-privilege grants.
3. Forward migration with tested downgrade or documented forward-recovery strategy.
4. Service-layer business rules; HTTP handlers remain orchestration boundaries.
5. OpenAPI request/response/error contract.
6. Authorization, audit, idempotency and approval behavior.
7. Unit, PostgreSQL integration, RLS-negative, concurrency and API contract tests.
8. Exact-head CI evidence, reproducible container build and migration qualification.
9. Operator/developer documentation, telemetry and recovery implications.
10. Independent review before merge or release.

## PR #41 implementation checkpoint — 2026-12-09

The following is source-level progress only. It does not satisfy any phase exit gate until exact-head CI, disposable PostgreSQL integration, tenant-negative tests, browser E2E and independent review pass.

- **Phase 0:** pinned toolchain, Dev Container, Compose and role/migration bootstrap are present. Exact-head Rust Core qualification run 48294971963 failed at workflow startup with zero jobs; no Cargo fmt, Clippy, build or test result is available. On exact head `e58112092c151200826a448ce2d82992c5a381ff`, Supabase CLI Migration run 48294969495, Tenant Hook run 48294969526 and RLS ACL run 48294969626 all completed successfully on disposable PostgreSQL fixtures.
- **Phase 1:** supplier, purchase-order, approval, goods-receipt and source-linked purchase-return handlers exist. Browser procurement now exposes purchase-return draft/post flows. UOM conversion, lot/serial/expiry requirements, partial/over-receipt, return concurrency and full integration qualification remain open.
- **Phase 2:** movement, reservation, transfer and adjustment handlers plus database-maintained stock balances exist. A read-only `/inventory/stock/reconciliation` endpoint now compares movement-derived on-hand and active reservation totals with balance projections. It does not repair drift; approved operator correction, concurrency qualification and inventory valuation/account mapping remain open.
- **Phase 3:** customer/order/confirmation/shipment flows and source-linked sales-return handlers exist. Browser Sales & Fulfillment now exposes sales-return draft/post flows. Pricing/tax policy, pick/pack/delivery lifecycle, credit notes, return disposition and order-to-cash atomicity tests remain open.
- **Phase 4:** finance draft invoice/receipt/payment forms and controlled invoice/settlement posting forms are exposed through existing Rust handlers. The browser supports one invoice allocation per settlement submission and loads tenant bank accounts, accounts and open periods. POS session/tender UI, signed provider webhooks, refund/reversal, variance approval and subledger-to-GL reconciliation qualification remain open.
- **Phase 5:** transactional outbox and worker implementation exist. Receiver-side deduplication, replay/crash/multi-worker staging qualification, alert thresholds and operator dead-letter workflows remain open.
- **Phase 6:** API contract documentation and OpenAPI coverage were extended for finance posting, returns and stock reconciliation. Full request/response schemas for every registered route, end-to-end workflow coverage, telemetry/load baselines, recovery rehearsal and independent approval remain open.

**Current PR:** `nyeinpyaesone-ui/arima#41`, branch `feat/v0-1-nginx-dev-proxy`. Keep the PR draft. Do not treat source presence, skipped checks, queued workflows or startup failures as qualification. No production Supabase ACL change, live migration, secret/configuration change, deployment or runtime cutover is authorized by this checkpoint.

## Current execution boundary

Implementation and qualification work remains on PR #41 branch `feat/v0-1-nginx-dev-proxy`, targeting `main`. Keep existing security and policy gates. This roadmap does not authorize live Supabase changes, production secrets/configuration changes, production migration, deployment or cutover.
## PR #41 execution update — 2026-12-10

- **Supplier invoice matching:** Rust supplier-invoice posting now performs a PO-backed three-way match inside the posting transaction. Every invoice line must reference a line on the source PO; item and unit price must match the approved PO line; invoice quantity must be positive and not exceed accepted quantity_received less quantities on other POSTED supplier invoices. PO lines are locked in stable UUID order before prior posted consumption is read, preventing concurrent invoice postings from consuming the same receipt quantity. No automatic price/quantity tolerance is enabled; a price variance requires an approved PO amendment.
- **Query support:** Alembic revision `0021_supplier_invoice_match_indexes` adds a tenant-scoped partial index for PO-line invoice-consumption lookups. Revision `0020_outbox_worker` remains its parent; existing migration history is not rewritten.
- **Commits:** `b18b102` implements the posting guard; `68dfd65` adds the matching index; `7a72ab4` corrects the partial-index predicate expression.
- **Qualification:** these changes are committed to the existing PR branch. The Rust Core and PHP workflows again reported `startup_failure` with zero jobs on the implementation head; therefore no Cargo compilation, Clippy, Rust tests, Composer validation or PHPUnit result is claimed. The migration has not been applied to any hosted or production database.
- **Still open:** supplier prepayment lifecycle and application, supplier credit notes and AP aging/reconciliation, return-to-GL rules, PostgreSQL end-to-end and concurrency tests, full procurement-to-payment qualification, and independent accounting review.

## Supplier advance workflow — 2026-12-10

- The Rust API and Alembic revision 0023_supplier_advances provide tenant-scoped advance requests, different-user approval, bank-to-advance-asset payment posting, and advance application to posted supplier invoices. Journal entries, audit records, allocations and idempotency completion are committed in the same PostgreSQL transaction.
- The Finance browser screen now exposes request, approval, payment and invoice-application actions and lists tenant-scoped advances. Payment requires an active bank account, an explicit active asset account and an open accounting period. Application requires a posted supplier invoice and an open period; the API derives the AP liability account from that invoice's posted journal.
- The UI is an authenticated workflow client only. It does not choose tenant identity or accounting mappings and does not replace server-side validation.
- This is implementation progress, not qualification. The latest exact-head Rust Core and PHP Integration Client workflows (65c467b010d763ae2c445a4a71459e2834352e95) both failed at startup with zero jobs. No Cargo, Clippy, Rust tests, Composer/PHPUnit, Alembic upgrade/downgrade, supplier-advance PostgreSQL integration, concurrency, or browser E2E result is claimed.
- Still required for this slice: refund/reversal as compensating journals, explicit advance-to-invoice reconciliation reporting, migration and trigger integration tests, concurrent application tests, browser tests for approval separation/idempotent retries/disconnect behavior, and independent accounting review.


## AI agent foundation — 2026-12-10

- Added a Rust/Axum AI planning module with Ollama and OpenAI-compatible provider support, bounded request/response sizes, TLS-only remote endpoints, disabled redirects, and configurable timeout.
- Added tenant-scoped, RLS-protected AI run history with idempotency and audit records. The prompt itself is not persisted.
- Added one read-only tool: supplier code/name search. It is tenant-scoped, requires the existing `procurement.suppliers.read` permission, caps results at 20, and audits allowed/denied tool use. No arbitrary SQL/HTTP/shell or write tools are registered.
- Added an AI Agent screen to the authenticated browser workspace. It reuses the existing in-memory OIDC session, supports prompt submission and run history, escapes model output before rendering, and labels every proposal as pending review/not executed.
- Local Compose defaults to a host-managed Ollama endpoint and model. Compose does not provision or download an LLM; a developer must start the host provider. The provider remains optional and no production AI endpoint or secret is configured.
- **Qualification outstanding:** Rust Core and PHP jobs continue to report runner `startup_failure` with zero jobs on the current head. No Cargo/Clippy/Rust tests, Alembic migration run, provider connectivity, model-output contract, tenant-permission integration, or browser E2E pass is claimed. The AI slice is not production-ready.
- Next: restore CI runner startup; run Alembic upgrade/downgrade/re-upgrade; add PostgreSQL tests for AI RLS, idempotency, tool permission denial and cross-tenant isolation; test Ollama/OpenAI-compatible provider contracts; then browser E2E. Add further tools only after permission and ERP domain review.

## AI interrupted-run recovery — 2026-12-10

- Added Alembic revision `0025_ai_run_recovery`. AI runs now retain a tenant-matched FK to their idempotency record; the database guard makes that link immutable.
- Authenticated AI create/list/detail requests recover up to 25 tenant-local runs older than five minutes using `FOR UPDATE SKIP LOCKED`. Each recovered run becomes `FAILED/interrupted`, its original idempotency response becomes replayable with HTTP 503, and an audit event is committed in the same transaction.
- Added a PostgreSQL-backed Rust test covering recovery, audit creation and idempotent replay. The Rust Core and migration workflows now assert Alembic head `0025_ai_run_recovery`.
- Implementation is committed on PR #41's existing branch. The Rust Core and PHP workflows again failed with `startup_failure` and zero jobs on the preceding head; no Rust compile/test or Composer/PHPUnit result is available. The new migration and recovery test are therefore implemented but not yet qualified.


## Consolidated post-merge security qualification — PR #51 (2026-12-12)

- Add Alembic revision `0026_supplier_advances_force_rls` to force RLS on supplier advances and their allocations without rewriting an applied revision.
- Qualify tenant RLS through catalog discovery, explicitly including `public.tenants` (whose tenant key is `id`) and preserving the separately verified outbox tenant-registry boundary.
- Enforce the 1 MiB AI provider response limit while consuming chunks, rejecting an over-limit chunk before appending it; include the exact-boundary and overflow unit test.
- Restore the recorded Supabase foreign-table migration as a guarded source reconstruction, add a forward-only tenant-hook ACL correction, and qualify both against disposable local PostgreSQL fixtures. Do not replay the already-recorded foreign-table migration against the connected hosted project.
- These changes are consolidated source work, not a release approval. Exact-head Rust/PostgreSQL and Supabase qualification must pass again after this combined commit; independent security, ERP-domain and accounting review remains required.
- No hosted database, Auth hook activation, secret, deployment or production runtime was changed.


## AR/AP aging query optimization — isolated work branch

- Refactored receivables and payables aging into one PostgreSQL statement. Posted settlements and, for AP only, posted/effective supplier advances are aggregated once per invoice; invoice details and currency summaries derive from the same open-item result.
- Replaced the timestamp-to-date column cast with a timezone-equivalent exclusive next-day cutoff so the tenant/status/created_at partial indexes can be considered by PostgreSQL without changing the session-timezone date boundary.
- Added forward-only Alembic revision `0027_aging_report_indexes`, following the supplier-advance forced-RLS revision `0026_supplier_advances_force_rls`. The new partial indexes are built concurrently; no applied migration was edited.
- Added disposable PostgreSQL coverage for posted, draft, future-dated and cross-tenant settlement allocations, AP advance applications, aging buckets, and the inclusive as-of-day cutoff. Query-plan/representative-volume benchmarking remains a separate qualification gate.
- Work is isolated on `work/issue-52-aging-query`; no hosted migration has been applied.

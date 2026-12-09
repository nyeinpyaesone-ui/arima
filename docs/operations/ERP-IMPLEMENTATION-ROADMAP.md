# ARIMA v0.1.0 — ERP implementation roadmap

This is the maintained v0.1.0 execution sequence. Deliver complete, auditable business workflows in dependency order; a route, schema, module folder or passing unit test alone does not make a capability complete.

## Product and architecture guardrails

- Rust/Axum is the target API; Python/FastAPI remains the compatibility and parity reference until an approved cutover.
- PostgreSQL is the authoritative business and financial store. Keep one Alembic migration lineage; SQLx is the Rust query/transaction layer, not a competing migration history.
- Runtime and worker roles are separate, non-superuser and NOBYPASSRLS. Tenant context is transaction-scoped; audit and idempotency are part of business transactions.
- Redis is optional ephemeral coordination/cache only. It is not the financial ledger, durable queue or source of truth.
- AI/automation must not bypass business policies or participate in authoritative financial commits.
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

## Deferred beyond v0.1.0

Do not block the core business workflow on HCM/payroll, manufacturing/MRP, CRM/campaigns, advanced forecasting, broad AI agents, multi-region, microservices, Kubernetes production hosting, a message broker or a frontend stack that is not present in this repository. Kubernetes staging qualification is separately approved under ADR-011 and does not authorize production hosting or cutover. Revisit other deferred capabilities only through a scoped requirement and architecture decision after the v0.1.0 release gates.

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

## Current execution boundary

Implementation and qualification work remains on PR #41 branch 'feat(infra): add Nginx least-connections load balancing', targeting `main`. Keep existing security and policy gates. This roadmap does not authorize live Supabase changes, production secrets/configuration changes, production migration, deployment or cutover.

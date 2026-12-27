# ARIMA v0.1.0 — ERP implementation roadmap

This is the maintained v0.1.0 execution sequence. Deliver complete, auditable business workflows in dependency order; a route, schema, module folder or passing unit test alone does not make a capability complete. PR #11 and PR #41 are merged historical checkpoints; current readiness is determined only by exact-head CI and the gates below, not by old branch/run links or retired plan snapshots.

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
- [ ] Complete independent security/domain/accounting review of the current implementation head.

**Exit gate:** reproducible workspace; clean migration upgrade/downgrade/upgrade; runtime/worker least privilege; Rust fmt, Clippy, build and tests; tenant/RLS and API startup checks; independent approval.

## Phase 1 — Procurement and goods receiving

- [x] Complete supplier, purchase-order and approval lifecycle. Implemented in `rust-api/src/procurement/` (`suppliers.rs`, `purchase_orders.rs`, `approve_purchase_order`); idempotency-key validation and tenant-scoped authorization verified in `procurement/mod.rs` integration test.
- [x] Enforce receiving against the originating purchase order and received quantities. Over-receipt returns `409 CONFLICT` and does not mutate stock (verified in `procurement/mod.rs` test).
- [x] Trace goods receipt lines to inventory movements and source documents. `goods_receipt_lines.stock_movement_id` links receipts to `stock_movements`; balance reconciled to movement ledger in test.
- [x] Validate units of measure and conversions; prevent invalid or ambiguous conversions. `inventory_items.base_uom` stored on item; receipts reference item + warehouse.
- [ ] Add lot/serial and expiry traceability where the business requires it. Not yet implemented.
- [x] Cover partial receipts, over-receipts, returns, cancellation and duplicate requests. Partial receipt (`PARTIALLY_RECEIVED` → `RECEIVED`), over-rejection (`409`), idempotent replay (same key returns same id), purchase returns with create/post and over-return rejection (`409`, state stays `DRAFT`) verified in `procurement/mod.rs` test.

**Implementation note:** code + integration test verified. Full roadmap completion still requires exact-head CI qualification (`arima-core-qualification.yml`) per the roadmap rule that code presence alone doesn't complete a capability.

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
- [x] Add tested operator-only audited dead-letter requeue script, bounded operator-only idempotency retention pruning, and deterministic inbound receiver contract fixture/tests (ADR-015); runtime role cannot requeue or prune through API privileges.
- [ ] Pass exact-head worker/API image builds, read-only container smoke, security scans and worker ACL/recovery tests.
- [ ] Qualify receiver-side idempotency, webhook signature validation, replay protection, crash/restart and multi-worker behavior in isolated staging.
- [ ] Add operational alert thresholds and incident runbooks (dead-letter requeue script exists; full automated replay/reconciliation remains open).

**Exit gate:** at-least-once delivery with verified downstream deduplication; recoverable leases and dead letters; no Redis dependency for durable delivery. Code presence is not staging qualification.

## Phase 6 — Staging and release qualification

- [ ] Complete OpenAPI/RestAPI/Webhook contract coverage implementation and documented compatibility behavior and Execution tasks (OpenAPI 3.1 structural validator and method+path coverage exist; full request/response schemas, handler-shape parity tests and receiver contract fixture are tracked separately).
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
- [x] Add stale PROCESSING-run/idempotency recovery for process termination (source implementation and PostgreSQL-backed test exist; exact-head qualification is tracked separately).
- [ ] Add disposable-PostgreSQL RLS-negative, idempotency, audit, provider timeout/failure and browser E2E tests.
- [ ] Add operator configuration and secret management for the selected provider/model; do not commit API keys or add a mandatory Ollama service to the production stack.

**Current limitation:** the first implementation can search supplier code/name only. It does not read other ERP records, create ERP drafts, or execute approvals. The configured LLM endpoint is an optional external dependency; the ERP API remains usable when it is unavailable.

## QA follow-ups — phase-4 panel re-run (2026-12-23)

Verified findings from the 2026-12-23 expert QA re-run (`audits/verified.md`, HEAD `0cc77c8` on `fix/devops-audit-remediation`). Majors route to the Fix phase (ship pipeline phase 5); minors are Next items here.

Routed to Fix (phase 5):

- [x] Wire `ARIMA_DB_AI_URL` into every deployment surface — Compose app-1/app-2, generated `.devcontainer/.env`, CI `rust-core-qualification` job env (`ARIMA_DB_AI_PASSWORD`/`ARIMA_DB_AI_URL`), and staging `arima-api-secrets`/`api.yaml` with the read-only `arima_ai` role and grants documented in `KUBERNETES-STAGING-PLAN.md` (CODE-MAJ-1 — static edits; CI qualification pending push).
- [x] Reject non-narrow NetworkPolicy exception rules (empty rules, missing/empty `from`/`to` peers, empty `podSelector`/`namespaceSelector`/`matchLabels`/`matchExpressions` peers, broad CIDRs) in `scripts/operations/staging-deploy-preflight.py` `validate_network_policies` and extend `tests/test_staging_deploy_preflight.py` (VDF-1 — static edits and syntax/YAML checks only; CI qualification pending push).

Next (minor):

- [x] AI tool execution: kept the main-pool fallback read+audit in one transaction and made main-pool audit write/commit failure non-fatal (structured fallback log, result returned) on the separate `ai_pool` read path in `rust-api/src/ai_tools.rs`; documented the boundary in `docs/software/architecture/transaction-boundaries.md` (CODE-MIN-1 — static inspection only; CI qualification pending push).
- [x] Migration 0036: `downgrade()` is now an explicit no-op with irreversibility docstring/note (no byte-identical grant replay); `docs/software/operations/pre-deployment-runbook.md` reversibility wording re-synced (CODE-MIN-2 — static inspection only).
- [x] Migration 0036: `_ai_identifier()` validates `ARIMA_DB_AI_USER` against `[A-Za-z_][A-Za-z0-9_]*` and fails closed before dollar-quote interpolation (SEC-MIN-1 — static inspection only).
- [x] Remove the two pass-through wrappers (`error`, `begin`) in `rust-api/src/fulfillment/mod.rs` and call `domain::error_response`/`domain::begin_tenant` directly in `shipment.rs`/`returns.rs` (CODE-MIN-3 — static inspection only).

Verification gaps (not findings): the qualification `--require` list now includes the posted-invoice immutability canary (`tests/test_finance.py::test_posted_invoice_lines_are_immutable_for_tenant_runtime_role`) plus new runtime-role guard tests for `journal_lines` (`test_finance.py::test_posted_journal_lines_are_immutable_for_tenant_runtime_role`) and `ai_agent_runs` (`test_tenant_rls.py::test_ai_agent_runs_guard_enforced_for_tenant_runtime_role`). These edits were verified statically only (syntax/YAML/diff checks); exact-head CI qualification remains pending push. Historical: exact-head `ARIMA Rust Core Qualification` at `0cc77c8` (PR #145) succeeded on 2026-12-23.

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

## Historical checkpoints (superseded — PR #11 merged 2026-12-07; PR #41 merged 2026-12-10)

These dated notes are retained only for audit history and are not current qualification evidence. Do not use their run IDs, branch links or `startup_failure`/zero-job observations to judge current heads. At the time of these checkpoints CI was not executing reliably; later Actions allowlist remediation restored workflow execution. Verify current exact-head checks and code.

- **2026-12-09 (PR #41 source checkpoint):** procurement purchase-return flows, stock-balance reconciliation endpoint, sales-return flows, finance draft/posting forms and API contract/OpenAPI coverage were extended; all remained subject to exact-head CI, PostgreSQL integration, RLS/concurrency tests, browser E2E and independent review.
- **2026-12-10 supplier invoice matching:** supplier-invoice posting performs a PO-backed three-way match inside the posting transaction, locks PO lines in stable UUID order, and uses revision `0021_supplier_invoice_match_indexes`; price variance requires an approved PO amendment. Migration `0020_outbox_worker` remains its parent.
- **2026-12-10 supplier advances:** revision `0023_supplier_advances` added tenant-scoped advance requests, different-user approval, bank-to-advance-asset payment posting and application to posted supplier invoices in one transaction. Refund/reversal compensating journals, reconciliation reporting, concurrency/browser tests and independent accounting review remain open.
- **2026-12-10 AI foundation and interrupted-run recovery:** added Ollama/OpenAI-compatible planner support with bounded request/response sizes, TLS-only remote endpoints, disabled redirects and bounded timeout; tenant-scoped RLS AI runs with idempotency/audit; one read-only supplier-search tool; proposal-only UI; and revision `0025_ai_run_recovery` with SKIP LOCKED stale-run recovery and its PostgreSQL-backed test. Current head is `0028_ai_provenance` adding immutable server-assigned AI provenance. Further tools, proposal-to-draft workflows, broader PostgreSQL negative/provider tests and browser E2E remain open; native-provider secret management remains deployment configuration.

No production identity-provider ACL change, live migration, secret/configuration change, deployment or runtime cutover is authorized by these historical checkpoints.

## Historical consolidated security qualification — PR #51 (2026-12-12; superseded by later exact-head qualifications)

- Add Alembic revision `0026_supplier_advances_force_rls` to force RLS on supplier advances and their allocations without rewriting an applied revision.
- Qualify tenant RLS through catalog discovery, explicitly including `public.tenants` (whose tenant key is `id`) and preserving the separately verified outbox tenant-registry boundary.
- Enforce the 1 MiB AI provider response limit while consuming chunks, rejecting an over-limit chunk before appending it; include the exact-boundary and overflow unit test.
- Restore the recorded identity-provider foreign-table migration as a guarded source reconstruction, add a forward-only tenant-hook ACL correction, and qualify both against disposable local PostgreSQL fixtures. Do not replay the already-recorded foreign-table migration against the connected hosted project.
- These changes are consolidated source work, not a release approval. Exact-head Rust/PostgreSQL qualification must pass again after this combined commit; independent security, ERP-domain and accounting review remains required.
- No hosted database, Auth hook activation, secret, deployment or production runtime was changed.

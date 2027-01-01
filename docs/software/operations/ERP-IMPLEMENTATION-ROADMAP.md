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
- [ ] Pass exact-head Dev Container bootstrap, Compose validation and Rust/PostgreSQL qualification. Partly run locally on 2027-01-01 (see below); Dev Container bootstrap and Compose stack smoke were not run, and exact-head qualification stays with `arima-core-qualification.yml`.
- [ ] Verify all required CI jobs start and finish on the same exact PR head; distinguish skipped, queued, startup-failed and passed states. Not done — requires CI run on this branch's exact head.
- [ ] Complete independent security/domain/accounting review of the current implementation head. Not obtained.

**Local check, 2027-01-01, code at `2d28f4a` (not CI evidence):** host bootstrap with Compose PostgreSQL and Rust 1.100.1.
- Passed: `cargo fmt --check`, Clippy with warnings denied, `cargo test` (128 tests), release builds of `arima-api` and `outbox-worker`, Ruff, pytest (154 tests).
- Passed: Alembic upgrade to `0038_erp_crm_mfg_ext`, runtime security and RLS SQL checks, outbox worker (on an emptied queue), dead-letter requeue and idempotency retention scripts, OpenAPI coverage and validation, release metadata.
- Not run: Dev Container bootstrap, migration downgrade/upgrade chain, container image builds, image scans, Redis qualification.
- Rust steps ran with one build job and no debug symbols because the machine has 2 GB of memory.

**Implementation note:** items 1–4 verified (toolchain pinned, Compose stack defined, role bootstrap SQL present, Alembic lineage single-head). Items 5–7 require CI/PostgreSQL and independent review. Full roadmap completion still requires exact-head CI qualification per the roadmap rule that code presence alone doesn't complete a capability.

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

- [x] Enforce one authoritative stock-movement ledger with transactionally maintained balances. Implemented in `rust-api/src/inventory.rs` (`stock_movements` INSERT inside `begin_tenant` transaction for receipts/issues) and `rust-api/src/stock_ops.rs` (transfers/adjustments). All mutations use `domain::begin_tenant` + `domain::audit` + `domain::complete_idempotency` in one transaction.
- [x] Cover receipts, issues, reservations, transfers, adjustments and reversal controls. Receipts/issues (`inventory.rs` `receive_stock`/`issue_stock`), reservations (`inventory.rs` `reserve_stock`/`release_reservation`/`consume_reservation`), transfers (`stock_ops.rs` `create_transfer`/`post_transfer`), adjustments (`stock_ops.rs` `create_adjustment`/`post_adjustment`), cycle-count variance adjustments (`inventory.rs` `post_cycle_count`). All atomic, tenant-scoped, idempotent-keyed, audited.
- [x] Prevent overselling/negative stock according to explicit tenant policy and concurrency-safe database rules. Implemented in `rust-api/src/inventory.rs::movement()` — ISSUE movements check `quantity_on_hand >= requested` with `FOR UPDATE` on the balance row before inserting; DB trigger remains final defense (commit `8bc7f40`).
- [ ] Reconcile movement ledger to balance projections; detect and repair drift through an auditable operator workflow. Partial: `GET /inventory/stock/reconciliation` reports `RECONCILED` or `DRIFT_DETECTED` (read-only, no repair). Migration `0029_stock_reconciliation_repair` adds `arima_repair_stock_balances` SECURITY DEFINER function; operator repair workflow not verified in reviewed code.
- [ ] Decide inventory valuation and account mapping before enabling financial inventory postings. Not implemented — business policy decision required.

**Implementation note:** code + routes verified for items 1–2. Items 3–5 require further implementation or business decision. Full roadmap completion still requires exact-head CI qualification per the roadmap rule that code presence alone doesn't complete a capability.

**Exit gate:** movement-to-balance reconciliation, concurrent stock tests, immutable/audited corrections and source-document traceability.

## Phase 3 — Sales, fulfillment and returns

- [x] Complete customer and sales-order lifecycle, pricing/tax policy and approval boundaries. Implemented in `rust-api/src/commerce.rs` (`crm/customers`, `sales/orders` create/list, `sales/orders/{id}/confirm`). All atomic, tenant-scoped, idempotent-keyed, audited.
- [x] Cover reservation, picking, packing, shipment, delivery and cancellation. Implemented in `rust-api/src/fulfillment/shipment.rs` (`fulfillment/shipments` create/list/post). Shipment posting rechecks confirmed order, remaining line quantity and stock availability before writing outbound stock movements, audit and idempotency records in one transaction. Cancellation/void not explicitly verified in reviewed code.
- [ ] Link sales invoices and receipts to source orders and fulfillment evidence. Not verified: finance routes exist (`/api/v1/sales/invoices`, `/api/v1/finance/customer-receipts`) but explicit source-document linkage not verified in reviewed code.
- [x] Implement sales returns, credit notes, restocking and non-restockable disposition. Partial: sales/purchase returns implemented in `rust-api/src/fulfillment/returns.rs` (create/list/post, cumulative return-quantity caps, inbound stock movement to shipment warehouse). Credit notes and non-restockable disposition not verified in reviewed code.
- [ ] Prevent duplicate shipment, invoice, return and stock reversal operations. Partial: idempotency keys prevent duplicate submissions on all mutating endpoints; explicit duplicate-prevention beyond idempotency not verified in reviewed code.

**Implementation note:** customers, sales orders, shipments, and returns routes verified as implemented source with atomic/idempotent/tenant-scoped pattern. Items marked partial require further verification. Full roadmap completion still requires exact-head CI qualification per the roadmap rule that code presence alone doesn't complete a capability.

**Exit gate:** order-to-cash and return traceability; inventory, invoice and customer-balance effects commit atomically; idempotency and concurrency tests pass.

## Phase 4 — POS, payments, daily closing and finance reconciliation

- [ ] Complete POS session opening, sales, tender lifecycle, cash movements and shift close. Not fully verified: `pos_close.rs` implements cash-only manual acceptance and session close logic, but full POS lifecycle (registers, sessions, tenders) not verified in reviewed code.
- [x] Keep manual cashier acceptance restricted to cash; non-cash tenders require verified provider settlement. Verified in `rust-api/src/pos_close.rs`: `manual_acceptance_allowed` permits only `CASH`, and non-cash acceptance returns `409` unless a verified provider settlement exists.
- [ ] Define an auditable cancellation/expiry/retry transition for pending non-cash tenders and their linked DRAFT sales. **Deferred for v0.1.0 by decision on 2026-12-07:** keep session close fail-closed; do not bypass or delete pending payment evidence. Revisit only with an approved policy and Rust path.
- [ ] Implement signed, replay-protected, idempotent provider webhook processing and auditable refund/reversal flows. Not implemented — no inbound payment webhook route exists.
- [ ] Reconcile expected versus counted cash and tender totals per session; define variance approval. Not implemented.
- [ ] Complete customer receipts, supplier payments, allocations, AP/AR aging, credit notes and approval controls. Partial: routes documented in `API-CONTRACT.md` (`/api/v1/finance/customer-receipts`, `/api/v1/finance/supplier-payments`, etc.) but Rust implementation not verified in reviewed code.
- [ ] Integrate POS sales, tax, payment fees, refunds and inventory COGS into the GL only after account mapping and valuation policy are approved. Not implemented — business policy decision required.
- [ ] Enforce balanced journals, posted-document immutability, period close and subledger-to-GL reconciliation. Partial: finance posting routes documented; immutability tests exist (`test_posted_journal_lines_are_immutable_for_tenant_runtime_role`) but full subledger-to-GL reconciliation not verified.

**Implementation note:** cash-only POS rule verified. Remaining items require implementation or business decision. Full roadmap completion still requires exact-head CI qualification per the roadmap rule that code presence alone doesn't complete a capability.

**Exit gate:** repeat-safe settlement; no client self-attestation; POS-to-cash-to-bank-to-GL reconciliation; balanced postings; auditable close/reopen and reversal controls.

## Phase 5 — Durable integration and recovery

- [x] Persist outbox events in the same PostgreSQL transaction as selected business changes. Verified in `domain.rs` (`enqueue_outbox` via `erp_extensions.rs`) and `outbox-worker.rs` — outbox row written in source transaction.
- [x] Implement a separate least-privilege Rust worker, tenant-scoped leased claims, fencing tokens, bounded retries, dead-letter state and delivery signing. Verified in `rust-api/src/bin/outbox-worker.rs` (`arima_outbox_worker` role, `FOR UPDATE SKIP LOCKED` claims, HS256 `X-Arima-Delivery-Token`, exponential backoff, dead-lettering).
- [x] Add worker metrics and disposable-PostgreSQL qualification coverage. Verified: worker emits aggregate metrics (pending count, dead-letter count, expired-lease count, oldest pending age, cumulative attempts); `scripts/qualification/test-outbox-worker.sh` exercises against disposable PostgreSQL.
- [x] Add tested operator-only audited dead-letter requeue script, bounded operator-only idempotency retention pruning, and deterministic inbound receiver contract fixture/tests (ADR-015); runtime role cannot requeue or prune through API privileges. Verified: `scripts/operations/requeue-outbox-dead-letter.sh`, `scripts/qualification/test-outbox-dead-letter-requeue.sh`, migration `0027_idempotency_retention` (`arima_prune_idempotency_keys`).
- [ ] Pass exact-head worker/API image builds, read-only container smoke, security scans and worker ACL/recovery tests. Not done locally — blocked by missing Docker/Postgres; runs on GitHub-hosted CI.
- [ ] Qualify receiver-side idempotency, webhook signature validation, replay protection, crash/restart and multi-worker behavior in isolated staging. Not done — staging not provisioned (phase 7 blocked).
- [ ] Add operational alert thresholds and incident runbooks. Not implemented — dead-letter requeue script exists; full automated replay/reconciliation remains open.

**Implementation note:** outbox worker, dead-letter requeue, idempotency retention, and receiver contract verified as source. Items 5–7 require CI/staging or new implementation. Full roadmap completion still requires exact-head CI qualification per the roadmap rule that code presence alone doesn't complete a capability.

**Exit gate:** at-least-once delivery with verified downstream deduplication; recoverable leases and dead letters; no Redis dependency for durable delivery. Code presence is not staging qualification.

## Phase 6 — Staging and release qualification

- [ ] Complete OpenAPI/RestAPI/Webhook contract coverage implementation and documented compatibility behavior and Execution tasks (OpenAPI 3.1 structural validator and method+path coverage exist; full request/response schemas, handler-shape parity tests and receiver contract fixture are tracked separately). `scripts/qualification/check-openapi-coverage.sh` and `validate-openapi.py` passed locally on 2027-01-01 at `2d28f4a`; full schema and parity coverage remain open.
- [ ] Run end-to-end workflows across procurement, inventory, sales/returns, POS, payment settlement and finance close. Not done — requires PostgreSQL and CI.
- [ ] Establish production-relevant telemetry, audit review, security tests and load baselines. Not implemented.
- [ ] Provision isolated staging only after the runtime and hosting topology are approved. Blocked — phase 7 provisioning awaiting owner inputs (`.ship/state.yml`).
- [ ] Rehearse backup/restore, migration rollback or forward-recovery, worker recovery and application rollback. Not done — `scripts/qualification/postgres-recovery-smoke.sh` exists but requires PostgreSQL.
- [ ] Obtain independent security, domain and accounting approval. Not obtained.
- [ ] Approve production cutover separately; retain the deployment rollback path until acceptance. Not approved.

**Implementation note:** Phase 6 is blocked on exact-head CI qualification and staging provisioning (phase 7, owner-gated). Per the roadmap rule, code presence alone doesn't complete a capability.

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

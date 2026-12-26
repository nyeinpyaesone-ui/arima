# ERP domain requirements — review and conformance notes

**Reviewed:** `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` against current repository evidence (initial review base `89b8d3a`, current gap detail in `docs/software/integration/ERP-REQUIREMENTS-GAP-REGISTER.md`).
**Purpose:** separate (a) what the scope baseline gets wrong or omits, from (b) where current
implementation does not yet satisfy the baseline. Evidence is code/migration based.

## 0. Correction to initial review

The document's "Rust/Axum modular monolith, PostgreSQL, single Alembic migration lineage" is
**not** a contradiction. Per `AGENTS.md`, ADR-008 and ADR-009: Rust is the canonical target
runtime; `migrations/` (Alembic) is the single authoritative schema lineage and SQLx is the Rust
query/transaction layer, not a competing migration history. The Python/FastAPI `app/` remains the
production compatibility runtime until cutover gates pass. Recommended doc edit is a one-line
clarification, not a fix.

## 1. Requirements vs. repository evidence (conformance gaps)

| Requirement (doc) | Evidence in repo (current HEAD) | Status |
|---|---|---|
| §2 Audit records "request ID", actor, legal entity, redacted before/after, tamper evidence | `observability.rs`/`contract.rs` normalize `x-request-id`, echo it and set error-envelope `trace_id`; JSON logs are default (`logging.rs`); `request_context.rs` propagates the request ID into API audit inserts. Migration `0030_audit_chain` adds `request_id`, per-tenant `chain_seq`, `prev_hash` and `event_hash` with a trigger chaining every writer (including legacy backfill). Still no legal-entity, impersonator, IP/user-agent metadata, allowlisted before/after redaction, audited audit reads or WORM layer. | **Partial** |
| §3 Observability, §5.7 API governance | `/metrics` (`main.rs`, `observability.rs`) exposes build identity, DB readiness/pool and bounded HTTP series; health endpoints expose version/revision. No W3C `traceparent`/OpenTelemetry spans, tenant/actor log context, outbox lag metrics on API, dashboards/SLO burn alerts, rate limiting, uniform cursor pagination, ETag/If-Match or 202 job resources. | **Partial** |
| §2 Approval: configurable policy, immutable decision history | Approval logic is hand-rolled in `supplier_advances.rs`, `ai_agent.rs`, the routed `approve_purchase_order` handler (`procurement/purchase_orders.rs`) and other lifecycle handlers; no shared workflow engine, approval matrix, delegation/SLA or append-only transition history. | **Partial** |
| §3 Dependency/vulnerability scanning, SBOM/provenance | `.github/workflows/dependency-security.yml` runs cargo-audit, cargo-deny, PR dependency review and weekly schedule; `security-scans.yml` runs cargo-audit and HIGH/CRITICAL Trivy; pinned Trivy scans run in core qualification, publishing and staging deploy; release/publish attach SBOM/provenance. | **Implemented in CI; exact-head results remain release evidence** |
| §2/§5.2 Localization, currency, FX and tax | `currency` string columns with MMK default exist, but no currency master/minor-unit rounding, tenant timezone/locale, FX rates/revaluation/settlement gain-loss, or tax codes/rates/jurisdictions; no exchange-rate/FX code or tables. | **Not met** |
| §1.1 GL open-period checks, §5.3 period close | Accounting period tables exist (`0004`, `0006`) and posting requires an open period containing the effective date; no Future/Open/Closing/Closed/Reopened/Permanently-Closed lifecycle, close checklist/subledger gates, snapshots or dual-approved reopen. | **Partial** |
| Legal entity / multi-company (§5.1) | No `legal_entity`, `legal_entity_id`, `company_id`, intercompany or consolidation concept in `rust-api/src` or migrations. | **Not modelled** |
| §2 Idempotency with tenant-scoped keys, §5.5 workflows | Migration `0027_idempotency_retention` provides a bounded tenant-scoped operator pruning function (30-day minimum, AI-linked exclusion) with qualification tests; claim/replay/conflict behavior exists in `domain.rs`. No automated schedule, and key uniqueness is `(tenant_id,key)` rather than tenant+actor+route. No shared workflow/approval engine. | **Partial** |
| §3 API p95/p99, NFR-002 throughput/concurrency, availability/RTO/RPO | No recorded benchmark, capacity model, synthetic multi-tenant dataset, availability probe, restore-drill or failover evidence in repo. | **Unverified requirement** |
| §5.6 Transactional outbox, workers and webhooks | Outbox table and separate leased/fenced/retrying/signing `outbox-worker` exist; dead-letter requeue script and tests exist; `integrations.outbox.reconcile` is unused; no automated replay, lag alerts, scheduler/job tenant framework or inbound webhook verification route. | **Partial** |
| §5.7 API governance | `/api/v1` paths, `Idempotency-Key`, stable error envelope and `X-Request-Id` exist; no rate limiting, full cursor pagination standard, ETag/If-Match, 202 jobs, RFC 9457 `problem+json`, or schema-level OpenAPI conformance (coverage is method+path only). | **Partial** |
| §5.8 Security hygiene and privacy | OIDC/JWKS, RBAC, forced RLS, separate least-privilege roles, runtime ACL verifier, dependency/image scanning and release SBOM/provenance exist. No repository evidence for secret-manager/KMS/envelope-encryption controls, JIT break-glass/support access, file-upload controls, DSAR/legal-hold/retention workflows or hash-chained/WORM audit. | **Partial** |
| §5.9 Reporting, read models and data lifecycle | Posted-ledger reports, aging and posting-integrity checks exist; no async export jobs/signed downloads/quotas, outbox-built/rebuildable read models, partitioning/archival/purge automation or legal-hold override. | **Partial** |

## 2. Capabilities implemented that the baseline under-describes

The document should acknowledge these existing platform pieces so readers do not mistake them for
missing scope:

- Transactional outbox + separate leased outbox worker (`rust-api/src/bin/outbox-worker.rs`), with fencing, bounded retries, dead-letter state, signed delivery and operator requeue script/test.
- Request-id correlation middleware, JSON logging by default, `/metrics` with build identity/DB readiness/pool/HTTP series, versioned health endpoints, and normalized stable error envelopes (`observability.rs`, `logging.rs`, `contract.rs`, `main.rs`).
- OIDC/JWKS authorization-code + PKCE browser sign-in via public `/app/config.json` with in-memory token/verifier/state; paste-token fallback remains when OIDC client config is absent (`web/`, `main.rs`).
- PostgreSQL RLS with forced tenant isolation and non-owner/NOBYPASSRLS runtime roles, runtime ACL verifier (`scripts/db/verify-runtime-security.sql`) and grant source (`scripts/db/grant-runtime-privileges.sql`).
- Bounded tenant-scoped operator idempotency pruning (`0027`) with qualification tests; no runtime `DELETE` on `idempotency_keys`.
- Request-correlated, per-tenant hash-chained append-only audit events (`0030_audit_chain`) with a database trigger covering API and operator-script writers.
- AI run endpoints (`/api/v1/ai/agent/runs`, `/api/v1/ai/agent/runs/{run_id}`) with provenance/recovery, two read-only permission-checked tools (`procurement.search_suppliers` / `procurement.suppliers.read` and `inventory.search_items` / `inventory.items.read`) executed only through the dedicated read-only `arima_ai` pool, and unused `#[allow(dead_code)]` MCP descriptor/audit scaffolding with unit tests.
- Stock projection reconciliation repair through tenant-context-checked `SECURITY DEFINER` function (`0029_stock_reconciliation_repair`).
- Exact-decimal (`NUMERIC`) money/quantity handling.
- UOM tables and item-specific conversion factors; branches and branch-to-warehouse assignment.
- Customer master with credit limit and currency; credit limits are enforced at sales-order confirmation and direct sales-invoice creation, with exposed exposure/available-credit view (`rust-api/src/credit.rs`); AR collections Phase 1 adds overdue worklist, configurable deactivatable dunning levels, append-only dunning actions and promise-to-pay create/resolve under forced RLS, idempotency, audit and immutable triggers (`rust-api/src/collections.rs`, `0031_ar_collections`); treasury bank accounts and statement-line import.
- POS, stock transfer/adjustment posting, invoice posting and settlement slices (partial, documented
  in `docs/software/operations/business-modules.md`).
- Purchase-order approval is an existing workflow; it must not be described as wholly absent when identifying remaining procurement gaps.
- PO-backed supplier invoice posting performs a three-way check against accepted receipts, item, price and remaining quantity (`rust-api/src/invoice_posting.rs`); tolerance/exception handling and payment controls remain gaps.
- Sales returns already link to posted shipments and post inbound stock movements (`rust-api/src/fulfillment/returns.rs`); inspection/disposition and credit-note/refund linkage remain gaps.
- Procurement returns already link to posted goods receipts and post outbound stock movements (`rust-api/src/fulfillment/returns.rs`); PO revision history and debit-note/AP integration remain gaps.

## 3. Recommended edits to the scope baseline itself

The review package has incorporated these baseline edits: runtime/migration lineage clarification; stable requirement IDs and traceability; blocking decisions D1–D12; shared-platform requirements; measurable NFRs; observability, API governance, worker/webhook tenant context and outbox requirements; data retention/reporting/export; security hygiene; ownership and change-control conventions. The baseline remains Draft v1.1 pending named-owner approval.

## 4. Immediate code-level follow-ups (not doc edits)

- Audit request correlation and tamper-evident hash chaining through `0030_audit_chain` (per-tenant trigger-maintained chain, including operator-script writes); remaining gaps are legal-entity/impersonator/IP/user-agent metadata, before/after redaction policy and audited audit reads.
- Extend observability beyond request correlation/HTTP metrics: W3C trace propagation/spans, safe tenant/actor context, outbox lag/DLQ telemetry, dashboards, SLO burn alerts and runbooks.
- Keep the existing dependency/image scanning gates current and record exact-head results as release evidence.
- Add an automated schedule for the existing bounded operator-only idempotency pruning procedure; preserve its tenant scope and 30-day minimum, and tighten key scope to tenant+actor+route.
- Introduce a shared versioned approval/workflow primitive (including permission/SoD guards, delegation/SLA and append-only transition history) before more domains hand-roll approval fields.
- Add API governance controls: rate limiting with `429`/`Retry-After`, standard cursor pagination, ETag/If-Match, async job/export resources and schema-level OpenAPI conformance.
- Establish privacy/security and reporting gaps listed in `ERP-REQUIREMENTS-GAP-REGISTER.md` (secret/KMS controls, break-glass, legal hold/retention, async exports/read models) and record NFR verification evidence before claiming conformance.

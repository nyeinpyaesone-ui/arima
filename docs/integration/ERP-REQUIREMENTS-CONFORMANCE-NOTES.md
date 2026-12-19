# ERP domain requirements — review and conformance notes

**Reviewed:** `docs/integration/ERP-DOMAIN-REQUIREMENTS.md` against parent revision `89b8d3a`.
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

| Requirement (doc) | Evidence in repo (parent revision `89b8d3aba75f6ff2e95e2927fb81bd044ac44e85`) | Status |
|---|---|---|
| §2 Audit records "request ID" | `trace_id` exists in the error envelope (`rust-api/src/contract.rs`) but no request-id/correlation middleware populates it; tracing uses `fmt` only | **Not met** |
| §3 Observability not specified; §2 audit implies correlation | No `/metrics` route; `arima_outbox_metrics()` exists but runtime role is denied EXECUTE | **Gap in doc + code** |
| §2 Approval: configurable policy, immutable decision history | Approval logic present only in `supplier_advances.rs` and `ai_agent.rs`; no shared workflow/approval engine | **Partial** |
| §3 Dependency/vulnerability scanning (implied by supply-chain hygiene) | `.github/workflows/dependency-security.yml` runs cargo-audit, cargo-deny and dependency review; pinned Trivy image scans run in core qualification and staging deployment | **Implemented in CI; exact-head results remain release evidence** |
| §2 Localization: currency; MMK default | `currency` columns with MMK default exist, but no exchange-rate/FX, no revaluation, no tax codes/rates | **Multi-currency & tax not implemented** |
| §1.1 GL open-period checks | Accounting period tables exist (`0004_finance_core`, `0006_accounting_period_overlap`) | **Partially met** |
| Legal entity / multi-company | No `legal_entity`, `company_id` or intercompany concept in `rust-api/src` or migrations | **Not modelled** |
| §2 Idempotency with tenant-scoped keys | Migration `0027_idempotency_retention` provides bounded tenant-scoped operator pruning with a 30-day minimum; no automated scheduler exists | **Met, with scheduling gap** |
| §3 API p95 ≤ 200 ms; NFR-002 throughput/concurrency target of 100 req/s and 200 concurrent sessions | No recorded benchmark evidence in repo | **Unverified requirement** |

## 2. Capabilities implemented that the baseline under-describes

The document should acknowledge these existing platform pieces so readers do not mistake them for
missing scope:

- Transactional outbox + separate leased outbox worker (`rust-api/src/bin/outbox-worker.rs`).
- PostgreSQL RLS with forced tenant isolation and non-owner/NOBYPASSRLS runtime roles.
- Exact-decimal (`NUMERIC`) money/quantity handling.
- UOM tables and item-specific conversion factors; branches and branch-to-warehouse assignment.
- Customer master with credit limit and currency; treasury bank accounts and statement-line import.
- POS, stock transfer/adjustment posting, invoice posting and settlement slices (partial, documented
  in `docs/operations/business-modules.md`).
- PO-backed supplier invoice posting performs a three-way check against accepted receipts, item, price and remaining quantity (`rust-api/src/invoice_posting.rs`); tolerance/exception handling and payment controls remain gaps.
- Sales returns already link to posted shipments and post inbound stock movements (`rust-api/src/fulfillment/returns.rs`); inspection/disposition and credit-note/refund linkage remain gaps.
- Procurement returns already link to posted goods receipts and post outbound stock movements (`rust-api/src/fulfillment/returns.rs`); PO revision history and debit-note/AP integration remain gaps.

## 3. Recommended edits to the scope baseline itself

P0:
1. Clarify runtime vs. migration lineage (Rust/Axum + SQLx on one Alembic schema lineage, Python
   compatibility runtime until cutover). Reference ADR-008/009 and the roadmap guardrails.
2. Add a **requirement ID scheme** and acceptance-mapping convention (currently no stable IDs, so
   the roadmap cannot trace to the baseline).
3. Add **blocking-decisions register**: inventory costing method, payroll tax jurisdiction,
   depreciation method, legal retention schedule — and name the domains blocked by each.
4. Add shared-domain requirements: legal entity/multi-company/intercompany, multi-currency & tax,
   shared reference data/numbering, workflow/approval engine (the two partial slices show the
   absence of a shared engine is already causing duplication).

P1:
5. Make NFR targets measurable: define "standard operations" for p95, add throughput, SLO,
   RTO/RPO, backup cadence, data-volume targets, concrete JWT lifetime/skew, KMS/rotation, and
   RLS-vs-application scoping decision.
6. Add observability/API-governance requirement explicitly and tie it to the unpopulated `trace_id`.
7. Add background-worker/webhook tenant-context requirement and outbox consumer idempotency.
8. Add domain gap items from the accompanying gap register (tax, FX, returns/RMA, three-way match,
   lot/serial genealogy, WIP/variance accounting, etc.).

P2:
9. Add data retention/reporting/export requirements and analytics read-model statement.
10. Add security hygiene items (SBOM consumption, vulnerability scanning, file uploads, break-glass).
11. Add document owners, version/change control, and release acceptance criteria.

## 4. Immediate code-level follow-ups (not doc edits)

- Populate `trace_id` from a request-id middleware and make logs structured/JSON.
- Add a `/metrics` path or grant a safe metrics contract; decide metric ownership.
- Maintain the existing dependency/image scanning gates and record exact-head results as release evidence.
- Add an automated schedule for the existing bounded operator-only idempotency pruning procedure; preserve its tenant scope and 30-day minimum.
- Introduce a shared approval/workflow primitive before more domains hand-roll approval fields.

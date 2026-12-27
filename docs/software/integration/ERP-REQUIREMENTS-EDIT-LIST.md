# ERP requirements: prioritized edit list

Effort: **S** ≤ 1 day, **M** 2–5 days, **L** > 1 week.

> Historical review plan based on parent revision `89b8d3aba75f6ff2e95e2927fb81bd044ac44e85` / ADR-008 / ADR-009 / AGENTS.md. The approved requirements baseline, once accepted, is authoritative; this file records the original recommendations and should not be used as live implementation status:
> - P0-1 corrected: Alembic is the accepted single schema lineage (Rust/SQLx reads it); do not
>   replace it with a Rust-native migration tool without an accepted ADR.
> - P0-15 corrected: RLS defense-in-depth is already decided by ADR-009; the edit is to cite it
>   and define the exception policy instead of presenting it as an open question.

## P0 — Must fix before baseline approval

### P0-1 — Clarify runtime vs. migration lineage (not a contradiction)
- **Location:** Header, "Implementation architecture".
- **Issue:** "Rust/Axum … single Alembic migration lineage" reads as a contradiction to newcomers
  because Alembic is Python. Per ADR-008/009 and the roadmap guardrails it is intentional: Rust is
  the canonical target runtime; Python/FastAPI is the compatibility runtime until cutover; Alembic
  is the single authoritative schema history and SQLx is the Rust query/transaction layer.
- **Edit:** Replace with: *"Implementation architecture: Rust/Axum modular monolith as the canonical target runtime (Python/FastAPI remains the production compatibility runtime until cutover gates pass), PostgreSQL system of record, and one authoritative Alembic migration lineage under `migrations/`. SQLx is the Rust query and transaction layer and does not maintain a competing migration history. Applied revisions are immutable; schema changes are append-only and CI-verified against the migration head."*
- **Effort:** S

### P0-2 — Correct "approved baseline" status and add document control
- **Location:** Header, "Status".
- **Issue:** Document claims approved baseline while blocking decisions and P0 gaps remain; no version, approver, date, owner or review cadence.
- **Edit:** Change to: *"Status: Draft for baseline approval. Approval is gated on closure of all P0 items. Version 1.0 — Owner: [role], Approver: [role/body], Approval date: [date], Next review: [date or event]."*
- **Effort:** S

### P0-3 — Add requirement IDs, owners, priorities, acceptance mapping and DoD
- **Location:** All §1 tables, §2 bullets, §3 rows; add "Requirement conventions" subsection.
- **Issue:** No stable IDs, named owners, priority, verification/acceptance-test mapping or Definition of Verified, so requirements cannot be traced or signed off.
- **Edit:** Require every requirement to have: `ID` (e.g., `FIN-GL-001`, `XD-001`, `NFR-PERF-001`), `Requirement` (shall statement), `Owner` (role), `Priority` (Must/Should/Could), `Phase`, `Verification method` (test/analysis/demo/inspection), `Acceptance test ID`. Add DoD: *"Implemented; automated tests including negative/cross-tenant cases pass; audit, idempotency and authorization assertions pass; migration and rollback documented; observability and runbook updated; threat/privacy review completed where applicable; acceptance owner signs off."* Maintain a traceability matrix from requirement ID to test/evidence.
- **Effort:** M

### P0-4 — Add change control, dependency map and sequencing
- **Location:** New §5; governance subsection.
- **Issue:** No change-control process, decision log or dependency/sequencing plan; domains depend on unresolved decisions and shared foundations.
- **Edit:** Add: *"Approved baseline changes require a versioned RFC/PR referencing requirement IDs, rationale, domain/data-model impact and owner approval; architecture decisions are recorded as ADRs."* Add §5 "Dependencies and sequencing" with phases: Phase 0 foundations (identity/tenant/legal entity, RBAC/RLS, reference data, workflow engine, audit, outbox, numbering); Phase 1 Finance/HCM/SCM core; Phase 2 Manufacturing/CRM; include entry/exit gates and cross-domain dependencies. Align phases with the existing `ERP-IMPLEMENTATION-ROADMAP.md` rather than inventing a second sequence.
- **Effort:** M

### P0-5 — Add legal entity/multi-company model, intercompany and consolidation
- **Location:** §1.1 and §2; add "Organization and legal entity" cross-domain subsection.
- **Issue:** Tenant-only model omits legal entities, multi-company accounting, intercompany postings and consolidation—fundamental to GL, tax, inventory and payroll design.
- **Edit:** Add: *"Hierarchy: Tenant → Legal Entity → Business Unit/Plant/Warehouse. Every financial, inventory, payroll and tax record is scoped to a legal entity; tenant context never substitutes for legal-entity context. Each legal entity has its own chart-of-accounts mapping, fiscal calendar, functional currency, tax registration and document number series. Intercompany transactions use defined counterparties and transfer-pricing rules, generate due-to/due-from postings and reconcile in consolidation. Consolidation supports multi-entity trial balances, closing/average rate translation, intercompany eliminations, minority interests and a consolidation audit trail."* Add Finance rows for "Multi-entity GL", "Intercompany", "Consolidation".
- **Effort:** L

### P0-6 — Define shared reference data: UoM, currency/FX, tax, numbering, rounding
- **Location:** §2; §1.1, §1.3.
- **Issue:** Shared masters are assumed but unowned and unversioned; multi-UoM, multi-currency/FX, tax and numbering cannot be implemented consistently. "MMK is a supported default for this deployment" conflicts with multi-tenant/multi-entity localization.
- **Edit:** Add: *"Shared, effective-dated, versioned reference data scoped to tenant or legal entity with maker-checker and audit: units of measure with conversion factors and rounding (including non-decimal/catch-weight quantities); currencies with ISO 4217 minor units; FX rates by rate type (spot, period-average, historical), source, effective date and revaluation rules; tax codes, rates, jurisdictions, exemptions and inclusive/exclusive pricing; document number series per legal entity/document type/fiscal year with gap-free transactional allocation and void rules. Monetary records retain transaction, functional and reporting currency amounts; FX gains/losses and period-end revaluation post per policy."* Replace MMK sentence with: *"Each legal entity has a functional currency; MMK is the default for Myanmar entities and may be overridden per tenant. Reporting currency is set per consolidation."*
- **Effort:** L

### P0-7 — Add fiscal period and close management
- **Location:** §1.1 General Ledger; §2.
- **Issue:** Only "open-period/date checks" exist; no period calendar, close checklist, subledger gates, reopen controls or year-end carry-forward.
- **Edit:** Add: *"One fiscal calendar per legal entity with period states Open → Closing → Closed → Reopened-with-approval. Close checklist has tasks, owners, dependencies and evidence; subledger close gates (AR, AP, Inventory, Fixed Assets, Payroll) precede GL close; posting validates period and module status and rejects closed-period postings. Close produces immutable snapshots. Reopen requires dual approval, reason and audited adjusting entries. Year-end carry-forward and opening balances are controlled and reconciled."*
- **Note:** Accounting-period tables already exist (`migrations/versions/0004_finance_core.py`, `0006_accounting_period_overlap.py`); describe the required end state and mark current partial coverage.
- **Effort:** M

### P0-8 — Add shared workflow/state-machine engine
- **Location:** §2; §1 lifecycle rows (approvals, orders, work orders, journals).
- **Issue:** Workflows, approvals and transitions are referenced ad hoc in several domains; no shared engine, versioning or transition history.
- **Edit:** Add: *"All multi-step lifecycles (requisition→PO→receipt→invoice→payment, quote→order→fulfillment→invoice, work-order release→complete, journal draft→post→reverse, approval chains) run on a shared versioned state-machine engine. Definitions are effective-dated and versioned; instances pin their version. Transitions enforce guard conditions, permissions, tenant/legal-entity scope and segregation of duties. Every transition writes append-only history (actor, timestamp, request ID, before/after state). Invalid transitions fail with a stable error code. Timers, SLA escalation, delegation and in-flight instance migration policy are explicit."*
- **Note:** Current approvals are hand-rolled only in `supplier_advances.rs` and `ai_agent.rs`.
- **Effort:** L

### P0-9 — Add transactional outbox and eventual-consistency model
- **Location:** §2; §3 Horizontal scale.
- **Issue:** Cross-domain side effects need reliable delivery without distributed transactions; current text has idempotency but no outbox, delivery semantics or consistency window.
- **Edit:** Add: *"Domain state and integration events commit in the same PostgreSQL transaction via a transactional outbox. Dispatcher delivers at-least-once with bounded retries, exponential backoff, dead-letter queue and controlled replay; consumers are idempotent per event ID and enforce ordering per aggregate key. No distributed transaction coordinator is introduced. Document freshness/consistency windows for read models, notifications and external callbacks. Event schemas are versioned and contract-tested; outbox backlog/lag is monitored with alerts; poison messages are quarantined with an operator runbook."*
- **Note:** Outbox table + leased worker already exist (`rust-api/src/bin/outbox-worker.rs`); document the implemented semantics and remaining gaps (automated replay, unused reconcile permission).
- **Effort:** L

### P0-10 — Extend tenant context to workers, jobs and webhooks
- **Location:** §2 Tenant isolation; §3 Concurrency, Horizontal scale, Authorization.
- **Issue:** Isolation only covers request-derived identity; background workers, scheduled jobs, outbox consumers, reports and webhooks have no defined tenant/legal-entity context and can leak data or exhaust shared capacity.
- **Edit:** Replace the tenant isolation bullet with: *"Every execution path—HTTP request, background job, scheduled task, outbox consumer, webhook/callback, report/export and administrative action—resolves an immutable `tenant_id` (and `legal_entity_id` where applicable) from verified, persisted source data. Job/event payloads carry identifiers validated against the referenced aggregate; client-supplied headers are never trusted. Workers set the same database session/RLS context as API roles before querying. Caches, queues, rate-limit buckets, search indexes and temporary files are tenant-keyed. Per-tenant quotas prevent noisy-neighbor exhaustion; cross-tenant access fails closed and is tested."*
- **Effort:** M

### P0-11 — Convert blocking non-goals into explicit decision gates
- **Location:** §4 bullet 4; affected rows in §1.1, §1.2, §1.3, §1.4; new "Blocking decisions" subsection.
- **Issue:** Inventory costing, payroll tax jurisdiction, depreciation method and retention schedule are deferred, but affected requirements cannot be completed or accepted without them; no owner, date, impact list or done-gate.
- **Edit:** Replace the bullet with a decision register: *"Affected requirements remain Draft and cannot be marked Verified until the decision is recorded in an ADR and approved by the named owner: D1 inventory costing/valuation method — blocks Inventory valuation, Manufacturing costing/WIP-variance and COGS posting; D2 payroll tax jurisdictions and statutory rules — blocks Payroll, payroll→GL and tax remittance; D3 depreciation method/useful-life policy — blocks Fixed Assets schedules, disposal and GL postings; D4 legal retention schedule and legal hold rules — blocks privacy deletion/retention, audit retention and archival."* Include Owner, Required-by gate, Status, Target date.
- **Effort:** M

### P0-12 — Close Finance control gaps
- **Location:** §1.1 AP, AR, GL; §2.
- **Issue:** Missing 3-way match, credit limits/collections/dunning, tax determination and FX revaluation/gain-loss. Intercompany, close and consolidation are covered by P0-5/P0-7; multi-currency by P0-6.
- **Edit:** Add controls:
  - AP: *"3-way match of PO–goods receipt–invoice with tolerance rules, mismatch hold and exception approval before payment; payment runs batched with dual approval; vendor bank-detail change verification."*
  - AR: *"Credit limit and credit hold checked at order and invoice; exposure view; collections worklist with dunning levels/schedules, promise-to-pay and write-off approval; realized/unrealized FX gain/loss posting and period-end AR/AP revaluation."*
  - Tax: *"Tax determination per legal entity, jurisdiction, item and customer, including inclusive/exclusive pricing, exemptions and withholding; tax reports reconcile to GL control accounts."*
- **Note:** Credit-limit columns exist on customer master (`business-modules.md`), but enforcement, dunning, FX and tax are absent.
- **Effort:** L

### P0-13 — Define workload for latency and concurrency NFRs
- **Location:** §3 API latency and Concurrency rows.
- **Issue:** "p95 below 200 ms" has no operation class, payload, dataset or environment; "10 concurrent users" is not a meaningful throughput target and omits error rate/p99.
- **Edit:** Replace with measurable rows:
  - *"API latency: p95 ≤ 200 ms and p99 ≤ 500 ms for standard operations—single-record read by ID, paginated list (≤ 50 items) and single-entity create/update with ≤ 10 KB JSON—measured server-side at ingress, warm cache, reference dataset at §[sizing] volume, ≤ 1% error rate; external provider latency excluded; reports, exports and bulk operations governed separately."*
  - *"Concurrency/throughput: sustain a mixed workload of 100 req/s (80% read / 20% write) and 200 concurrent authenticated sessions per reference deployment, with zero lost updates and zero cross-tenant leakage (proposed baseline; confirm in capacity model). Record hardware, pool size, runtime role, dataset and duration; include a hot-tenant/noisy-neighbor test."*
- **Effort:** M

### P0-14 — Add availability, RTO/RPO, backup cadence and data-volume assumptions
- **Location:** §3 new rows; §3 closing paragraph.
- **Issue:** No availability SLO, recovery objectives, backup/restore requirements, or sizing assumptions; performance and scale targets are therefore unverifiable.
- **Edit:** Add:
  - *"Availability: 99.9% monthly API availability excluding announced maintenance; measured by external synthetic and real-user SLOs; alerting on error-budget burn."*
  - *"Recovery: RTO ≤ 4 hours, RPO ≤ 15 minutes for production tenant data. Backups: continuous WAL/PITR plus daily full/snapshot and incremental backups, encrypted, offsite/cross-region; documented retention; restore or tenant-level recovery test at least quarterly with recorded evidence."*
  - *"Sizing: approved capacity model states tenants, legal entities, users/sessions, SKUs/locations, open orders, transactions and journal lines per year, documents/attachments and audit/event volumes, with 3-year growth. Performance tests run at 1× and 2× reference volume."*
- **Effort:** M

### P0-15 — Cite the already-decided RLS isolation model and define exceptions
- **Location:** §2 Tenant isolation; §3 Concurrency and Authorization rows.
- **Issue:** Tests mention "runtime role" and "PostgreSQL tests" but the document never states the isolation model explicitly, even though ADR-009 already mandates RLS.
- **Edit:** Add: *"Isolation is defense-in-depth per ADR-009: every tenant-owned table has non-null `tenant_id` (and `legal_entity_id` where applicable) with PostgreSQL RLS enabled and forced; transaction-local context is set from verified identity; runtime role is non-owner, non-superuser and lacks `BYPASSRLS`; repositories also scope by tenant. CI verifies RLS catalog coverage (including `verify-runtime-security.sql`) and runs negative cross-tenant tests across API, workers, reports and exports. Any RLS exception requires an ADR with an expiry date and compensating test coverage."*
- **Effort:** S

### P0-16 — Make JWT lifetime and validation concrete
- **Location:** §3 Authentication row; §2.
- **Issue:** "Short-lived signed JWT" is untestable; no TTL, clock skew, algorithm allowlist, key-cache/rotation or revocation expectations.
- **Edit:** Replace with: *"OIDC authorization-code + PKCE; asymmetric signed access tokens (RS256/ES256 with algorithm allowlist), max lifetime ≤ 15 minutes, clock skew tolerance ≤ 60 seconds; issuer, audience, expiry and token-use validated. JWKS cached ≤ 15 minutes; key rotation supports overlap ≥ 2× token lifetime. Refresh lifecycle and session revocation remain owned by the configured OIDC provider; no local password or refresh-token implementation. Privileged/support sessions are short-lived and revocable."*
- **Effort:** S

### P0-17 — Replace "AES-256-equivalent" with KMS/rotation requirements
- **Location:** §3 At rest row.
- **Issue:** "Equivalent" is not testable; scope, key management, rotation and separation are unspecified.
- **Edit:** Replace with: *"All production data at rest—PostgreSQL, backups/snapshots, object storage/attachments and logs containing tenant data—is encrypted with AES-256 using cloud-provider KMS-managed keys. Use envelope encryption for application-level secrets and sensitive fields as required; separate keys per environment and data class; automatic rotation at least every 12 months or provider maximum; key access restricted and audited; verified by configuration evidence and restore test."*
- **Effort:** S

### P0-18 — Remove TLS "where supported" ambiguity
- **Location:** §3 Transport row.
- **Issue:** "Where supported" permits undocumented exceptions and leaves boundaries unspecified.
- **Edit:** Replace with: *"TLS 1.3 mandatory at public ingress and for service-to-service/database connections where supported by the platform; TLS 1.2 permitted only for named external integrations or managed-service constraints with a time-boxed approved exception and compensating controls. Plaintext transport prohibited. HSTS enabled at ingress; certificates auto-rotated; verified by configuration scan and TLS tests in staging/CI."* Track exceptions in a register with owner and expiry.
- **Effort:** S

### P0-19 — Make compliance alignment applicable, owned and testable
- **Location:** §3 Compliance row; §2 Privacy; §4 final bullet.
- **Issue:** GDPR/SOC 2/ISO alignment lacks applicability assessment, scope, owner, evidence cadence; SOC 2 is an attestation and GDPR applies only where relevant.
- **Edit:** Replace target with: *"Compliance obligations are determined per market, tenant and legal entity and recorded in a compliance register owned by [CISO/DPO], reviewed at least annually. Control mapping targets ISO/IEC 27001:2022 Annex A and SOC 2 Trust Services Criteria; GDPR/UK GDPR and local privacy law apply where personal data or contracts require, with a named privacy owner. Evidence is collected continuously; controls are tested at least quarterly; independent assessment or penetration test occurs annually. Data residency and cross-border transfers are documented per tenant. Certification or attestation is not claimed until a report is issued."*
- **Effort:** M

## P1 — Should fix before build

### P1-1 — Add HCM organization, position management and change history
- **Location:** §1.2 Employee Directory; add "Organization and Positions" row.
- **Issue:** No position management, headcount control, effective-dated org hierarchy or transfer/reorganization history.
- **Edit:** Add: *"Positions with job/grade, cost center, headcount and incumbent; effective-dated org hierarchy, reporting lines, transfers, promotions and reorganizations with as-of-date history and future-dated changes; position freeze/close and change approval; manager hierarchy and org chart."*
- **Effort:** M

### P1-2 — Add payroll→GL, benefits and payroll disbursement controls
- **Location:** §1.2 Payroll.
- **Issue:** Payroll does not state GL posting or benefits administration; disbursement and bank-detail controls are missing.
- **Edit:** Add: *"Payroll run generates a balanced GL journal by entity, cost center and account with tax/statutory liability and accrual mapping, reversal and reconciliation to the payroll register before posting. Benefits: plan/eligibility rules, employee/employer contributions, payroll deductions, carrier files and effective dates. Disbursement: payment file generation with dual approval and bank-detail change verification."* Mark blocked by D2 (P0-11).
- **Effort:** M

### P1-3 — Add SCM inventory foundations: multi-UoM, lot/serial/expiry
- **Location:** §1.3 Inventory.
- **Issue:** Missing multi-UoM conversions, lot/serial tracking, expiry/shelf-life, quarantine and genealogy.
- **Edit:** Add: *"Items tracked by location and, where enabled, lot/serial; separate stocking/each UoM with conversion factors and rounding. Capture lot/serial on receipt, issue, transfer, count and return. Track expiry, retest and shelf-life dates; enforce FEFO/FIFO allocation per policy; quarantine and release require authority. Lot genealogy is queryable both directions; adjustments require reason codes and approval."*
- **Note:** UOM tables/conversions exist; wire-up into stock/order calculations is still pending per `business-modules.md`.
- **Effort:** L

### P1-4 — Add SCM transfers, cycle counts and stock adjustments
- **Location:** §1.3 Inventory/Warehouse.
- **Issue:** No inter-warehouse/in-transit transfers, cycle counting, or controlled adjustments and negative-stock policy.
- **Edit:** Add: *"Two-step transfers with in-transit location, dispatch/receipt discrepancy handling and ownership visibility. Cycle-count plans by ABC class/location/lot with blind counts, recount, approval and financial adjustment posting. Stock adjustments/reclassifications require reason and approval. Reservations/allocations and configurable prohibition of negative stock; bin/location validity enforced."*
- **Effort:** M

### P1-5 — Add SCM sourcing: RFQ/tendering, vendor onboarding, supplier returns
- **Location:** §1.3 Procurement.
- **Issue:** No RFQ/tendering, structured vendor onboarding/qualification, supplier returns or PO amendment control.
- **Edit:** Add: *"RFQ/tendering with multi-round supplier quotes, comparison, award approval, price validity and quote-to-PO conversion. Vendor onboarding includes due diligence, tax/registration and bank verification, sanctions/adverse-media screening status, qualification/category and expiring certificates; bank changes require verification and approval. Supplier returns and debit notes; PO revisions with history; 3-way match tolerances reference §1.1."*
- **Effort:** L

### P1-6 — Add SCM pricing/discounts, returns/RMA and transaction tax
- **Location:** §1.3; §1.5 Quotes.
- **Issue:** No price lists, discounts, rebates, customer returns/RMA or transaction tax behavior.
- **Edit:** Add: *"Price lists by customer/group/channel/currency with effective dates; volume/tier discounts, promotions and rebates; manual price overrides controlled by approval limits; price snapshot stored on order lines. Customer returns/RMA with authorization, receipt/inspection, disposition (restock/scrap/repair), credit-note/refund linkage and supplier-recovery path. Tax determined from the shared tax service, with inclusive/exclusive rounding and preserved tax lines on returns and credit notes."*
- **Effort:** L

### P1-7 — Add manufacturing subcontracting, backflush and capacity calendars
- **Location:** §1.4 Work Orders; Production Planning.
- **Issue:** No subcontracting, backflush issuance or capacity calendars/scheduling constraints.
- **Edit:** Add: *"Subcontracting: subcontract PO, component issue to vendor location, vendor WIP visibility, receipt/consumption reconciliation, service costs and scrap/return handling. Backflush: component issue per BOM ratio at operation completion with scrap factor, variance/exception review and permissioned manual override. Capacity calendars define shifts, holidays, maintenance blocks, work-center capacity and efficiency; finite/infinite scheduling produces overload warnings."*
- **Effort:** L

### P1-8 — Add manufacturing WIP/variance accounting, genealogy, sampling and spares
- **Location:** §1.4 Costing; Quality; Maintenance.
- **Issue:** Costing row omits WIP and variance accounting; quality omits sampling plans and certificates; maintenance does not link spare parts to inventory; lot genealogy is absent.
- **Edit:** Add: *"WIP accounting by order/operation for material, labor and overhead; variance calculation (material yield/price, labor rate/efficiency, overhead) per approved costing method (blocked by D1) with reconciliation to GL. Lot genealogy links finished goods to components/lots, suppliers and process parameters. Inspection plans support sampling (e.g., AQL/zero-accept), results, certificates and disposition. Maintenance spare parts link to inventory items with reservation, consumption to work order/asset and min/max replenishment."*
- **Effort:** L

### P1-9 — Add CRM territory, lead scoring and duplicate management
- **Location:** §1.5 Sales Pipeline; Contacts.
- **Issue:** No territory rules, configurable lead scoring or duplicate detection/merge.
- **Edit:** Add: *"Territory and ownership rules with assignment history and overlap resolution. Configurable lead scoring with explainable inputs and score snapshots. Duplicate detection across accounts/contacts/leads with merge/unmerge, survivor-field selection, audit of merged values and consent reconciliation."*
- **Effort:** M

### P1-10 — Add CRM per-channel consent, email sync and bulk import
- **Location:** §1.5 Contacts; Campaigns; add "Data Import".
- **Issue:** Consent is generic; no per-channel preferences, mailbox sync privacy rules or controlled bulk import.
- **Edit:** Add: *"Per-channel consent and preferences (email, SMS, phone, messaging) recording lawful basis, source, timestamp and proof; withdrawal propagates to campaigns and outbound integrations; suppression lists enforced. Email/calendar sync uses OAuth with least-privilege scopes, conflict handling, disconnect/purge and defined retention. Bulk import provides templates, validation, dry-run, duplicate checks, partial-error reporting, rate limits, idempotent re-run and audit."*
- **Effort:** L

### P1-11 — Add observability requirements
- **Location:** §2 new cross-domain bullet; §3 new row.
- **Issue:** No logging, metrics, tracing, alerting or log-hygiene requirements.
- **Edit:** Add: *"Structured logs, metrics and traces carry request ID, route, status and latency; tenant identifiers are pseudonymized where broadly accessible; secrets and PII are prohibited in logs. Dashboards cover RED/USE metrics, per-tenant latency/error views, outbox lag, queue depth and database saturation; SLO burn alerts and paging runbooks exist. Operational telemetry is separated from the business audit trail with defined retention and access."*
- **Note:** `trace_id` is populated from the normalized `x-request-id` in error envelopes; `/metrics` exposes build identity, DB readiness/pool and HTTP series. Structured JSON logging is the default (`ARIMA_LOG_FORMAT=text` for local text). No W3C `traceparent` propagation or OpenTelemetry export yet — see `docs/agents/DEVELOPER-GUIDE.md` — Known traps.
- **Effort:** M

### P1-12 — Add API versioning, pagination, rate limiting and error standards
- **Location:** §2 new "API contract" subsection.
- **Issue:** Pagination/export limits, rate limiting and API versioning are absent; no shared error/concurrency contract.
- **Edit:** Add: *"URI versioning (`/v1`) with documented deprecation (≥ 90 days and one prior minor release). Cursor pagination with opaque cursors, stable ordering, default page size 20 and maximum 100; offset pagination not used for large sets. Rate limits per tenant, user and endpoint with standard 429, `Retry-After` and limit headers; tenant quotas aligned with capacity model. OpenAPI is the contract source of truth; uniform error envelope with stable codes and request ID; `ETag`/`If-Match` optimistic concurrency on mutable resources; long-running operations return 202 plus job resource."*
- **Effort:** M

### P1-13 — Fully specify idempotency semantics
- **Location:** §2 Idempotency.
- **Issue:** No TTL, replay/conflict behavior, concurrent-request handling or scope boundaries.
- **Edit:** Replace bullet with: *"`Idempotency-Key` is required on unsafe endpoints; key scope is tenant + authenticated actor + route. Store request hash, in-flight/completed state and original response. Same key + same hash replays original status/body; same key + different hash returns 409; concurrent duplicate either waits or returns 409. Retain keys for at least 24 hours, and 7 days for financial mutations (proposed). External side effects are dispatched through the outbox; keys are never reused across routes."*
- **Note:** Existing `idempotency_keys` table has no TTL/pruning; add lifecycle as part of this edit.
- **Effort:** M

### P1-14 — Add security hygiene: secrets/SBOM, file uploads, break-glass
- **Location:** §2 new "Security operations" subsection; §3.
- **Issue:** Missing secrets/KMS handling, supply-chain scanning, upload controls and audited cross-tenant support access.
- **Edit:** Add three clauses:
  - *"Secrets are stored in a secret manager with workload identity, no long-lived secrets in repository or plain environment files, and rotation ≤ 90 days or provider-managed. Builds generate an SBOM, pin dependencies, scan images/dependencies and block unresolved critical/high findings; artifacts are signed. Remediation SLAs: critical 7 days, high 30 days. WAF/DDoS protection at ingress; penetration test before go-live and annually."*
  - *"Uploads enforce MIME/extension allowlist, size limits, malware scanning and quarantine before availability; images are re-encoded with metadata stripped; object keys are tenant-isolated and served only via short-lived signed URLs; uploads are never executed."*
  - *"Break-glass/support access is just-in-time (≤ 60 minutes), ticket-linked, MFA-protected, approved and fully audited/recorded; no standing cross-tenant administrator; use is reviewed after the fact; database break-glass uses a separate role."*
- **Effort:** L

### P1-15 — Define reporting, analytics read models and async export limits
- **Location:** §1.5 Analytics; §3; §2.
- **Issue:** No reporting architecture, freshness target, read-model isolation or export quotas/PII controls.
- **Edit:** Add: *"Operational reports read from tenant-scoped read models refreshed via outbox events with documented freshness (≤ 5 minutes unless stated); financial statements read from posted GL snapshots and reconcile to source. Large reports and exports run asynchronously (202 + job resource + completion event), with row/byte caps, per-tenant quotas, streaming generation and signed expiring download links. Exports redact PII by role and are audited. Analytics read models are isolated from OLTP load; metric definitions are versioned."*
- **Effort:** M

### P1-16 — Add interim privacy deletion/legal-hold rules
- **Location:** §2 Privacy; §4 D4.
- **Issue:** Retention/deletion obligation is unactionable until D4, and conflicts with audit/financial retention are unresolved.
- **Edit:** Add: *"Until D4 is approved, financial, audit and payroll records are not hard-deleted; deletion requests use a legal-review workflow with soft-delete/tombstone and restricted access. Legal hold suspends deletion and overrides tenant settings. Maintain a data map, DSAR export workflow with statutory timelines, processor register and cross-border transfer approvals. Backup deletion follows the approved retention schedule once set."*
- **Effort:** M

### P1-17 — Specify audit scope, tamper evidence and metadata redaction
- **Location:** §2 Audit.
- **Issue:** "Important reads/exports where legally appropriate" and "safe before/after metadata" are undefined; tamper-resistance mechanism and audit access are unspecified.
- **Edit:** Replace with: *"Mandatory audit events include authentication, authorization denials, role/permission changes, break-glass, master-data changes, financial postings/reversals, period close/reopen, exports/downloads, consent changes and configuration changes. Storage is append-only with hash chaining or WORM and restricted read access; audit reads are themselves audited. Before/after values use per-field allowlists with secret/PII redaction. Each event records actor, impersonator, tenant, legal entity, action, entity ID, request ID, IP/user agent and timestamp. Integrity checks run in CI and staging; retention follows D4."*
- **Effort:** M

### P1-18 — Define approval matrix and delegation rules
- **Location:** §2 Approval.
- **Issue:** "High-risk actions" is undefined; no delegation, escalation, expiry or emergency override rules.
- **Edit:** Replace with: *"Maintain an approval matrix by action and value threshold (payments, journals, POs, price overrides, credit notes, write-offs, master data, permissions). Requester and approver must be distinct, enforced by permissions including delegated approvers. Approvals expire, rejection/override requires a comment, and SLA breaches escalate. Delegation is time-boxed and audited. Emergency overrides require dual control and post-event review and run on the shared workflow engine."*
- **Effort:** M

### P1-19 — Specify webhook and callback security
- **Location:** §1.3 Logistics ("idempotent carrier callbacks"); §2.
- **Issue:** Inbound/outbound webhooks lack authentication, replay protection, tenant resolution and secret rotation.
- **Edit:** Add: *"Outbound webhooks are signed per-tenant HMAC secrets with timestamp, retried from the outbox and logged; secrets rotate with overlap. Inbound callbacks verify signature and timestamp within a ≤ 5-minute window, enforce replay cache/provider IP allowlist where available, resolve tenant from route plus verified payload, deduplicate by provider event ID and return 2xx only after durable enqueue. Unknown tenants or malformed events are quarantined."*
- **Effort:** M

### P1-20 — Define modular-monolith boundaries and ownership
- **Location:** Header architecture; new "Architecture rules" subsection.
- **Issue:** "Modular monolith" has no module map, schema ownership or dependency rules, inviting cross-module table coupling.
- **Edit:** Add: *"Define bounded modules aligned to domains. Each module owns its tables/schema and exposes only public service APIs and events; direct cross-module table writes are prohibited. An allowed-dependency graph (domain modules → shared kernel, no cycles) is enforced by architecture tests in CI. A transaction stays within one module; cross-module consistency uses the outbox and process managers. Module boundaries and exceptions are recorded in ADRs."*
- **Effort:** M

### P1-21 — Add legacy cutover and opening-balance migration requirements
- **Location:** New scope subsection; §4.
- **Issue:** No requirements for migrating legacy ERP data or reconciling opening balances.
- **Edit:** Add: *"Cutover scope per domain: GL opening trial balance, open AR/AP items, inventory quantities/lots/costs aligned to D1, fixed-asset register and accumulated depreciation, payroll YTD balances, open orders and BOMs. Migrations are repeatable, reconciled and signed off by data owners; dry runs and cutover/dual-run plans are required; migration history is audited. One-off migration scripts are excluded from runtime migration lineage."*
- **Effort:** L

### P1-22 — State payment/card-data scope
- **Location:** New scope boundary; §1.1 Cash Management/AP/AR.
- **Issue:** Card processing and PCI DSS applicability are unaddressed despite payment workflows.
- **Edit:** Add: *"Cardholder data is out of scope and must never be stored, processed or logged; any card payment uses a tokenized PSP hosted flow with scope documented under PCI DSS SAQ A. Bank payment files and bank-detail changes require dual control, encryption and audit. Adding card processing requires a separate PCI scope assessment."*
- **Effort:** S

### P1-23 — Add NFR verification matrix and test-environment requirements
- **Location:** §3 closing paragraph; new subsection.
- **Issue:** Qualification methods lack environment parity, tooling, workload profile, evidence storage and regression cadence.
- **Edit:** Add: *"An NFR verification matrix maps each NFR ID to test type, environment, dataset/profile, tool, pass threshold, evidence location and owner. Performance tests run in production-parity staging with synthetic multi-tenant data; baselines are recorded before release and compared on each regression run. Results record hardware, pool sizes, runtime roles and methodology; targets are requirements, not measured claims, until evidence is linked."*
- **Effort:** S

## P2 — Nice to have

### P2-1 — Add UI accessibility and localization conventions
- **Location:** §2 Localization; new UX quality subsection.
- **Issue:** No accessibility or UI-level localization expectations.
- **Edit:** Add *"Admin/operations UIs target WCAG 2.2 AA for core workflows; dates, numbers, time zones and UI language follow user locale while statutory document formats and currency precision follow legal-entity rules."*
- **Effort:** M

### P2-2 — Gate performance regressions in CI
- **Location:** §3.
- **Issue:** Performance targets are not tied to continuous regression checks.
- **Edit:** Add representative benchmark suite on merge/nightly with p95/p99 and query-count thresholds; fail or warn on budget breach; publish trend dashboard.
- **Effort:** M

### P2-3 — Schedule full DR failover exercises
- **Location:** §3 Backup/Recovery.
- **Issue:** Restore tests do not guarantee region/failover readiness.
- **Edit:** Require annual full failover/regional DR exercise in addition to quarterly restore tests; record RTO/RPO attainment and action items.
- **Effort:** M

### P2-4 — Expand analytics and forecast quality requirements
- **Location:** §1.3 Demand Planning; §1.5 Analytics.
- **Issue:** Forecast accuracy and CRM metric governance are only lightly specified.
- **Edit:** Define forecast accuracy/error metrics, reorder-point recalculation cadence, churn/LTV/ROI formula ownership and back-testing; versioned metric definitions.
- **Effort:** M

### P2-5 — Add notification templates and preference management
- **Location:** §2 / CRM.
- **Issue:** Notifications are implied by workflows but not governed.
- **Edit:** Central notification service with templates per locale/channel, opt-out/consent checks, retry/DLQ from outbox and delivery audit.
- **Effort:** M

### P2-6 — Publish API docs and client SDK strategy
- **Location:** §2 API contract.
- **Issue:** OpenAPI exists as contract source but developer experience is unaddressed.
- **Edit:** Publish versioned OpenAPI docs/portal, generated client SDKs where needed and a public deprecation calendar.
- **Effort:** S

### P2-7 — Add feature-flag and tenant-rollout controls
- **Location:** New delivery subsection.
- **Issue:** No controlled rollout mechanism for new modules or tenants.
- **Edit:** Require environment/tenant/legal-entity scoped feature flags with audit, kill switch and cleanup policy.
- **Effort:** M

### P2-8 — Plan data partitioning and archival automation
- **Location:** §3 Database; §2 Privacy.
- **Issue:** Large audit, event and ledger tables will need lifecycle management beyond retention policy.
- **Edit:** Define partitioning keys (tenant/time), archival to cold storage, index maintenance and restore-from-archive procedure once volumes are known.
- **Effort:** L

### P2-9 — Decide mobile/offline warehouse and field-sales scope
- **Location:** §1.3 Warehouse; §1.5 CRM.
- **Issue:** Barcode scanning and offline operation are unstated, which affects sync and conflict requirements.
- **Edit:** Add an explicit scope decision: online-only scanner UI initially, or offline queue with conflict resolution, device management and audit.
- **Effort:** M

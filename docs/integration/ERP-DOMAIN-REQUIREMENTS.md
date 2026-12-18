# ERP functional and non-functional requirements

**Product scope:** multi-tenant enterprise operations platform.  
**Implementation architecture:** Rust/Axum modular monolith as the canonical target runtime (Python/FastAPI remains the production compatibility runtime until cutover gates pass per ADR-008/ADR-009), PostgreSQL system of record, and one authoritative Alembic migration lineage under `migrations/`. SQLx is the Rust query and transaction layer and does not maintain a competing migration history; applied revisions are immutable and schema changes are append-only.  
**Status:** Draft for baseline approval (v1.1); feature status is tracked separately in `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md`.

## 1. Functional domains

### 1.1 Finance & Accounting

| Capability | Required behavior | Key controls |
|---|---|---|
| General Ledger | Chart of accounts, journal drafts/posting, trial balance, income statement, balance sheet | Debits equal credits; open-period/date checks; immutable posted journals; reversal workflow |
| Accounts Payable | Vendor master, invoice capture/validation, due dates, payment tracking | Duplicate invoice detection; approval limits; vendor/tenant scope |
| Accounts Receivable | Customer invoices, receipts/collections, aging | Allocation rules; credit notes; receivable subledger-to-GL reconciliation |
| Cash Management | Bank/cash accounts, statement import, reconciliation, cash forecast, liquidity view | Reconciliation audit; no silent balance adjustment |
| Fixed Assets | Asset register, capitalization, depreciation schedules, disposal | Depreciation policy and effective dates; disposal approval; GL integration |
| Budgeting | Versioned budgets, allocations, variance reporting, approvals | Segregation of duties; locked approved versions |

### 1.2 Human Capital Management

| Capability | Required behavior | Key controls |
|---|---|---|
| Employee Directory | Employee records, employment status, organization hierarchy | Field-level permissions; effective-dated changes |
| Payroll | Gross-to-net calculations, tax withholding, benefits, payslips | Jurisdiction-specific rules; payroll period lock; dual approval; immutable finalized payroll |
| Time & Attendance | Timesheets, leave, shifts, overtime | Time-zone and policy rules; approval; correction history |
| Performance | Goals, reviews, competency tracking | Restricted visibility; review cycles and audit |
| Recruitment | Requisitions, postings, applicants, interview and onboarding workflow | Applicant privacy; retention and consent controls |
| Learning | Courses, enrollments, skills, certifications | Expiry tracking; evidence and completion audit |

### 1.3 Supply Chain Management

| Capability | Required behavior | Key controls |
|---|---|---|
| Inventory | On-hand/reserved/available stock, locations, valuation | Append-only movements; concurrency-safe balances; valuation policy before financial posting |
| Procurement | Requisitions, supplier selection, purchase orders | Approval matrix; supplier and price history |
| Order Management | Sales orders, fulfillment, shipment coordination | Reservation/fulfillment state machine; partial shipments |
| Logistics | Shipments, carriers, tracking, delivery slots | Event history; idempotent carrier callbacks |
| Warehouse | Receiving, put-away, picking, packing, shipping | Scan/audit trail; quantity and location validation |
| Demand Planning | Forecasts, safety stock, reorder points | Versioned assumptions; explainable forecast inputs |

### 1.4 Manufacturing / MRP

| Capability | Required behavior | Key controls |
|---|---|---|
| BOM and Routings | Multi-level BOMs, revisions, operations and work centers | Effective dates; cycle detection; revision control |
| Production Planning | Master schedule, capacity and material requirements | Time-phased demand; lead times; finite/infinite capacity policy |
| Work Orders | Release/execute/complete orders and shop-floor reporting | Material issue/return; labor/time capture; controlled transitions |
| Quality | Inspection plans, results, non-conformance, corrective actions | Lot/serial traceability; quarantine and release authority |
| Costing | Standard/actual costs and variances | Approved cost method; reconciliation to GL; no implicit costing policy |
| Maintenance | Preventive schedules, maintenance work orders, downtime | Asset history; safety and downtime audit |

### 1.5 Customer Relationship Management

| Capability | Required behavior | Key controls |
|---|---|---|
| Contacts | Customer accounts, contacts, interaction and communication history | Consent, purpose limitation, access logging |
| Sales Pipeline | Leads, opportunities, stages, forecasting | Stage transition history; forecast snapshots |
| Campaigns | Campaign planning, execution, attribution and ROI | Consent/preferences; attribution definitions |
| Customer Service | Cases, SLA timers, knowledge base | Assignment history; SLA pause/escalation rules |
| Quotes | Quotes/proposals, approval, versioning and conversion | Price validity; approval thresholds; immutable accepted version |
| Analytics | Segmentation, churn and lifetime value | Documented metric definitions; tenant-scoped aggregates |

## 2. Cross-domain requirements

- **Tenant isolation:** every execution path—HTTP request, background job, scheduled task, outbox consumer, webhook/callback, report/export and administrative action—resolves an immutable `tenant_id` (and `legal_entity_id` where applicable) from verified, persisted source data; client-supplied headers are never trusted. Workers set the same database session/RLS context as API roles before querying. Caches, queues, rate-limit buckets, search indexes and temporary files are tenant-keyed. Per-tenant quotas prevent noisy-neighbor exhaustion; cross-tenant access fails closed and is tested.
- **RLS enforcement (per ADR-009):** every tenant-owned table has non-null `tenant_id` (and `legal_entity_id` where applicable) with PostgreSQL RLS enabled and forced; transaction-local context is set from verified identity; runtime role is non-owner, non-superuser and lacks `BYPASSRLS`; repositories also scope by tenant. CI verifies RLS catalog coverage and runs negative cross-tenant tests across API, workers, reports and exports. Any RLS exception requires an ADR with an expiry date and compensating test coverage.
- **Organization and legal entity:** hierarchy is Tenant → Legal Entity → Business Unit/Plant/Warehouse. Every financial, inventory, payroll and tax record is scoped to a legal entity; tenant context never substitutes for legal-entity context. Each legal entity has its own chart-of-accounts mapping, fiscal calendar, functional currency, tax registration and document number series. Intercompany transactions generate due-to/due-from postings and reconcile in consolidation; consolidation supports multi-entity trial balances, closing/average-rate translation, eliminations, minority interests and an audit trail.
- **Shared reference data:** effective-dated, versioned reference data scoped to tenant or legal entity with maker-checker and audit—units of measure with conversion factors and rounding; currencies with ISO 4217 minor units; FX rates by rate type, source and effective date with revaluation rules; tax codes, rates, jurisdictions, exemptions and inclusive/exclusive pricing; document number series per legal entity/document type/fiscal year with transactional allocation and void rules. Monetary records retain transaction, functional and reporting currency amounts; FX gains/losses and period-end revaluation post per policy.
- **Fiscal period and close:** one fiscal calendar per legal entity with period states (Open → Closing → Closed → Reopened-with-approval); close checklist with tasks, owners, dependencies and evidence; subledger close gates (AR, AP, Inventory, Fixed Assets, Payroll) precede GL close; posting validates period and module status and rejects closed-period postings; close produces immutable snapshots; reopen requires dual approval, reason and audited adjusting entries; year-end carry-forward and opening balances are controlled and reconciled.
- **RBAC:** granular permission codes, least privilege, role assignment scoped to tenant, and segregation of duties for sensitive approvals.
- **Audit:** append-only audit events with hash chaining or WORM and restricted read access (audit reads are themselves audited). Mandatory events include authentication, authorization denials, role/permission changes, break-glass, master-data changes, financial postings/reversals, period close/reopen, exports/downloads, consent changes and configuration changes. Record actor, impersonator, tenant, legal entity, action, entity ID, request ID, IP/user agent, timestamp, and allowlisted before/after metadata with secret/PII redaction.
- **Approval and workflow:** all multi-step lifecycles run on a shared versioned state-machine engine. Definitions are effective-dated and pinned per instance; transitions enforce guards, permissions and segregation of duties; every transition writes append-only history (actor, timestamp, request ID, before/after state). Maintain an approval matrix by action and value threshold; requester and approver must be distinct; approvals expire, rejections/overrides require a comment, SLA breaches escalate, and delegation is time-boxed and audited.
- **Transactional outbox and consistency:** domain state and integration events commit in the same PostgreSQL transaction; dispatcher delivers at-least-once with bounded retries, backoff, dead-letter queue and controlled replay; consumers are idempotent per event ID and order per aggregate key. Event schemas are versioned and contract-tested; outbox backlog/lag is monitored and poison messages have an operator runbook. No distributed transaction coordinator is introduced.
- **Idempotency:** `Idempotency-Key` is required on unsafe endpoints; key scope is tenant + authenticated actor + route. Store request hash, in-flight/completed state and original response. Same key + same hash replays the original response; same key + different hash returns 409; concurrent duplicates either wait or return 409. Retain keys for at least 24 hours (7 days for financial mutations, proposed). External side effects dispatch through the outbox; keys are never reused across routes.
- **API contract:** URI versioning (`/api/v1`) with documented deprecation (≥ 90 days and one prior minor release); cursor pagination with stable ordering, default page size 20 and maximum 100; rate limits per tenant/user/endpoint with standard 429, `Retry-After` and limit headers; OpenAPI is the contract source of truth; uniform error envelope with stable codes and request ID; `ETag`/`If-Match` optimistic concurrency on mutable resources; long-running operations return 202 plus a job resource.
- **Observability:** structured logs, metrics and traces carry request ID, route, status and latency; secrets and PII are prohibited in logs; dashboards cover RED/USE metrics, per-tenant latency/error views, outbox lag, queue depth and database saturation; SLO burn alerts and paging runbooks exist. Operational telemetry is separated from the business audit trail with defined retention and access.
- **Security operations:** secrets in a secret manager with workload identity and rotation ≤ 90 days; SBOM, dependency/image scanning and signed artifacts with critical/high findings blocking release; remediation SLAs (critical 7 days, high 30 days); file uploads enforce allowlist, size limits, malware scanning, quarantine and signed short-lived downloads; break-glass/support access is just-in-time (≤ 60 minutes), ticket-linked, MFA-protected and fully audited, with no standing cross-tenant administrator.
- **Localization:** explicit tenant timezone, locale, and currency. Each legal entity has a functional currency; MMK is the default for Myanmar entities and is not a hard-coded global assumption. Reporting currency is set per consolidation.
- **Privacy:** data minimization, retention/deletion policy, export, and lawful processing workflows for personal data. Financial/audit retention obligations take precedence where applicable and must be legally reviewed. Until the retention decision (D4) is approved, financial, audit and payroll records are not hard-deleted; deletion requests use a legal-review workflow with soft-delete/tombstone and restricted access, and legal hold suspends deletion.

## 3. Non-functional requirements and measurable acceptance

| Area | Target | Qualification method |
|---|---|---|
| API latency | p95 ≤ 200 ms and p99 ≤ 500 ms for standard operations—single-record read by ID, paginated list (≤ 50 items), single-entity create/update with ≤ 10 KB JSON—measured server-side at ingress, warm cache, reference dataset at sizing volume, ≤ 1% error rate; external provider latency excluded; reports, exports and bulk operations governed separately | Load test with dataset, hardware, pool size and concurrency recorded |
| Throughput / concurrency | Sustain 100 req/s mixed (80% read / 20% write) and 200 concurrent authenticated sessions per reference deployment with zero lost updates and zero cross-tenant leakage; include a hot-tenant/noisy-neighbor test (proposed baseline; confirm in capacity model) | Parallel API and PostgreSQL tests using runtime role; race assertions; load test recording hardware, pool size, dataset and duration |
| Availability / SLO | API monthly availability ≥ 99.9% per region; alerts on error-budget burn | Synthetic probes, request-level SLO metrics, incident and maintenance records reviewed monthly |
| Recovery and backup | Core OLTP: RTO ≤ 4 hours, RPO ≤ 15 minutes via point-in-time recovery. Reporting/analytics: RTO ≤ 24 hours, RPO ≤ 1 hour. Continuous WAL archiving with PITR, daily incremental and weekly full backups, offsite/cross-region copy, documented retention; backup keys separate from primary | Quarterly restore drill with measured restore time and data-gap evidence; annual full failover/regional DR exercise |
| Reference sizing | Approved capacity model states tenants, legal entities, users/sessions, SKUs/locations, open orders, transactions and journal lines per year, documents/attachments and audit/event volumes with 3-year growth; tests run at 1× and 2× reference volume | Versioned dataset generator; performance results recorded with hardware and parameters |
| Horizontal scale | Stateless API replicas; workers independently scalable; publish lag p95 ≤ 5 s, p99 ≤ 30 s | Multi-replica staging test; verify idempotency, outbox lag and shared DB correctness |
| Database | Query plans reviewed for tables above 1M rows; no sequential scan on tenant tables above 1M rows; tenant-leading indexes where applicable; bounded connection pools; `statement_timeout` 30 s API / 5 min jobs; `lock_timeout` 5 s | EXPLAIN (ANALYZE, BUFFERS) on reference data, CI plan-regression check, pool saturation and lock-contention reports |
| Transport | TLS 1.3 mandatory at public ingress and for service-to-service/database connections where supported; TLS 1.2 only for named external integrations or managed-service constraints with a time-boxed approved exception; plaintext prohibited; HSTS ≥ 1 year; certificates ≤ 90 days with automated renewal | Configuration scan, TLS tests and exception register review |
| At rest | AES-256 at rest for database, volumes, backups, object storage and logs with tenant data via KMS-managed keys; envelope encryption for sensitive fields (e.g. bank details, tax IDs); separate keys per environment/data class; rotation ≤ 365 days; key use logged | Configuration evidence, rotation log, decrypt-old-version test, restore test |
| Authentication | OIDC authorization-code + PKCE; asymmetric signed access tokens (RS256/ES256 allowlist, `alg=none` rejected), max lifetime ≤ 15 minutes, clock skew ≤ 60 s; validate `iss`, `aud`, `exp`, `nbf`, `jti`; JWKS cached ≤ 15 min, key-rotation overlap ≥ 2× token lifetime; refresh lifecycle and revocation owned by the OIDC provider; no local password/refresh-token implementation | Negative token tests, expired/revoked token tests, JWKS rotation test |
| Authorization | Tenant-scoped RBAC and explicit permission checks; defense-in-depth PostgreSQL RLS on all tenant-owned tables (forced), non-owner/NOBYPASSRLS runtime role, transaction-local context; exceptions require an ADR with expiry | Cross-tenant negative tests against every tenant-owned table, RLS policy coverage report, insufficient-permission tests, exception register |
| Audit | Append-only, tamper-resistant business audit trail with hash chaining or WORM; mandatory event set and redacted before/after metadata; audit reads themselves audited | Database privilege/trigger tests, integrity checks in CI/staging, audit completeness assertions |
| Compliance | Compliance obligations determined per market/tenant/legal entity and recorded in a compliance register owned by [CISO/DPO], reviewed at least annually; control mapping to ISO/IEC 27001:2022 Annex A and SOC 2 Trust Services Criteria; GDPR/UK GDPR and local privacy law apply where relevant; evidence collected continuously, controls tested quarterly, independent assessment/penetration test annually; data residency and cross-border transfers documented per tenant; no certification claim until a report is issued | Control mapping register, evidence samples, assessment report |

Targets are requirements, not current measured results. Record baseline and percentile methodology before reporting conformance. An NFR verification matrix maps each NFR to test type, environment, dataset/profile, tool, pass threshold, evidence location and owner; performance tests run in production-parity staging with synthetic multi-tenant data and baselines compared on each regression run.

## 4. Explicit non-goals until separately approved

- No microservice split or distributed transaction coordinator.
- No local password or refresh-token implementation that duplicates the selected OIDC provider.
- No production migration, deployment, secret change, or live infrastructure mutation through this scope document.
- No selection of inventory costing, payroll tax jurisdiction, depreciation method, or legal retention schedule without business and jurisdictional decisions (tracked as decision gates in §5).
- No claim of GDPR/SOC 2/ISO certification from code changes alone.

## 5. Blocking decisions register

Affected requirements remain Draft and cannot be marked Done until the decision is recorded in an ADR and approved by the named owner.

| ID | Decision needed | Domains blocked until decided | Owner role | Decision criteria |
|---|---|---|---|---|
| D1 | Inventory costing method (FIFO, weighted average, standard) | Inventory valuation, COGS, manufacturing costing, margin reporting | Finance Controller | Statutory/tax acceptability, volume of movements, variance policy, migration effort |
| D2 | Payroll tax jurisdictions, statutory tables and filing calendar | Payroll calculation, payslips, tax remittance reporting, HCM compliance | Head of Payroll with Tax Director | Operating jurisdictions, register of statutory updates, liability and audit exposure |
| D3 | Depreciation method, useful-life bands and component policy | Fixed Assets schedules, disposal and GL postings, tax depreciation reports | Finance Controller | Accounting standard, tax rules, asset class population |
| D4 | Legal retention schedule and statutory archive locations | Document retention, purge jobs, audit trail retention, privacy deletion, archival | Legal counsel | Per-jurisdiction statutes, litigation hold practice, data residency |
| D5 | Consolidation translation/elimination policy and minority-interest treatment | Consolidation runs, intercompany eliminations, group reporting | Group Finance Controller | Ownership structure, reporting standards, audit materiality |
| D7 | Fiscal calendar model and adjustment-period policy | Period tables, posting guards, close checklist, reporting comparatives | Finance Controller | Entity calendars, statutory deadlines, system complexity |
| D8 | Tax rounding level, compound tax and e-invoicing requirements | Tax engine, invoice output, jurisdiction integrations | Tax Director | Jurisdiction rules, invoice clearance mandates, reconciliation effort |
| D9 | Approval thresholds and segregation-of-duties matrix across entities | Approval workflows for AP, procurement, payroll, journals | Internal Control lead | Materiality, org design, audit findings |
| D10 | Gapless vs gap-tolerant numbering by document type and statutory sequences | Document numbering service and audit reporting | Compliance lead | Statutory requirement per jurisdiction, throughput, exception handling |
| D11 | Entity structure and jurisdictions in initial deployment | Legal entity setup, tax, payroll, consolidation, localization | Programme owner with CFO | Business scope, licensing, operational readiness |
| D12 | Primary and backup regions for data residency | Infrastructure, backup, DR, tenancy onboarding | Platform owner with Legal | Residency obligations, latency, cost |

> Shared-domain additions (legal entity/multi-company, multi-currency and tax, close management, reference data, workflow engine, internal integration, observability and API governance, security hygiene, data volume/reporting) are drafted in `ERP-REQUIREMENTS-PROPOSED-SECTIONS.md` pending acceptance into this baseline. Requirement-ID and traceability conventions are in `ERP-REQUIREMENTS-ID-SCHEME.md`; prioritized edits are in `ERP-REQUIREMENTS-EDIT-LIST.md`; domain gaps are in `ERP-REQUIREMENTS-GAP-REGISTER.md`; repo-evidence conformance is in `ERP-REQUIREMENTS-CONFORMANCE-NOTES.md`.

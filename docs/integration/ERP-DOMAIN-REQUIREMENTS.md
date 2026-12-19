# ERP functional and non-functional requirements

**Product scope:** multi-tenant enterprise operations platform.  
**Implementation architecture:** Rust/Axum modular monolith as the canonical target runtime (Python/FastAPI remains the production compatibility runtime until cutover gates pass per ADR-008/ADR-009), PostgreSQL system of record, and one authoritative Alembic migration lineage under `migrations/`. SQLx is the Rust query and transaction layer and does not maintain a competing migration history; applied revisions are immutable and schema changes are append-only.  
**Status:** Draft for baseline approval (v1.1); feature status is tracked separately in `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md`.

## 1. Functional domains

### 1.1 Finance & Accounting

| ID | Capability | Required behavior | Key controls |
|---|---|---|---|
|---|---|---|
| `ERP-FIN-GL-001` | General Ledger | Chart of accounts, journal drafts/posting, trial balance, income statement, balance sheet | Debits equal credits; open-period/date checks; immutable posted journals; reversal workflow |
| `ERP-FIN-AP-001` | Accounts Payable | Vendor master, invoice capture/validation, due dates, payment tracking | Duplicate invoice detection; approval limits; vendor/tenant scope |
| `ERP-FIN-AR-001` | Accounts Receivable | Customer invoices, receipts/collections, aging | Allocation rules; credit notes; receivable subledger-to-GL reconciliation |
| `ERP-FIN-CM-001` | Cash Management | Bank/cash accounts, statement import, reconciliation, cash forecast, liquidity view | Reconciliation audit; no silent balance adjustment |
| `ERP-FIN-FA-001` | Fixed Assets | Asset register, capitalization, depreciation schedules, disposal | Depreciation policy and effective dates; disposal approval; GL integration |
| `ERP-FIN-BUD-001` | Budgeting | Versioned budgets, allocations, variance reporting, approvals | Segregation of duties; locked approved versions |

### 1.2 Human Capital Management

| ID | Capability | Required behavior | Key controls |
|---|---|---|---|
|---|---|---|
| `ERP-HCM-EMP-001` | Employee Directory | Employee records, employment status, organization hierarchy | Field-level permissions; effective-dated changes |
| `ERP-HCM-PAY-001` | Payroll | Gross-to-net calculations, tax withholding, benefits, payslips | Jurisdiction-specific rules; payroll period lock; dual approval; immutable finalized payroll |
| `ERP-HCM-TNA-001` | Time & Attendance | Timesheets, leave, shifts, overtime | Time-zone and policy rules; approval; correction history |
| `ERP-HCM-PERF-001` | Performance | Goals, reviews, competency tracking | Restricted visibility; review cycles and audit |
| `ERP-HCM-REC-001` | Recruitment | Requisitions, postings, applicants, interview and onboarding workflow | Applicant privacy; retention and consent controls |
| `ERP-HCM-LRN-001` | Learning | Courses, enrollments, skills, certifications | Expiry tracking; evidence and completion audit |

### 1.3 Supply Chain Management

| ID | Capability | Required behavior | Key controls |
|---|---|---|---|
|---|---|---|
| `ERP-SCM-INV-001` | Inventory | On-hand/reserved/available stock, locations, valuation | Append-only movements; concurrency-safe balances; valuation policy before financial posting |
| `ERP-SCM-PROC-001` | Procurement | Requisitions, supplier selection, purchase orders | Approval matrix; supplier and price history |
| `ERP-SCM-ORD-001` | Order Management | Sales orders, fulfillment, shipment coordination | Reservation/fulfillment state machine; partial shipments |
| `ERP-SCM-LOG-001` | Logistics | Shipments, carriers, tracking, delivery slots | Event history; idempotent carrier callbacks |
| `ERP-SCM-WH-001` | Warehouse | Receiving, put-away, picking, packing, shipping | Scan/audit trail; quantity and location validation |
| `ERP-SCM-DEM-001` | Demand Planning | Forecasts, safety stock, reorder points | Versioned assumptions; explainable forecast inputs |

### 1.4 Manufacturing / MRP

| ID | Capability | Required behavior | Key controls |
|---|---|---|---|
|---|---|---|
| `ERP-MFG-BOM-001` | BOM and Routings | Multi-level BOMs, revisions, operations and work centers | Effective dates; cycle detection; revision control |
| `ERP-MFG-PP-001` | Production Planning | Master schedule, capacity and material requirements | Time-phased demand; lead times; finite/infinite capacity policy |
| `ERP-MFG-WO-001` | Work Orders | Release/execute/complete orders and shop-floor reporting | Material issue/return; labor/time capture; controlled transitions |
| `ERP-MFG-QA-001` | Quality | Inspection plans, results, non-conformance, corrective actions | Lot/serial traceability; quarantine and release authority |
| `ERP-MFG-CST-001` | Costing | Standard/actual costs and variances | Approved cost method; reconciliation to GL; no implicit costing policy |
| `ERP-MFG-MNT-001` | Maintenance | Preventive schedules, maintenance work orders, downtime | Asset history; safety and downtime audit |

### 1.5 Customer Relationship Management

| ID | Capability | Required behavior | Key controls |
|---|---|---|---|
|---|---|---|
| `ERP-CRM-CON-001` | Contacts | Customer accounts, contacts, interaction and communication history | Consent, purpose limitation, access logging |
| `ERP-CRM-PIPE-001` | Sales Pipeline | Leads, opportunities, stages, forecasting | Stage transition history; forecast snapshots |
| `ERP-CRM-CAMP-001` | Campaigns | Campaign planning, execution, attribution and ROI | Consent/preferences; attribution definitions |
| `ERP-CRM-CS-001` | Customer Service | Cases, SLA timers, knowledge base | Assignment history; SLA pause/escalation rules |
| `ERP-CRM-QUO-001` | Quotes | Quotes/proposals, approval, versioning and conversion | Price validity; approval thresholds; immutable accepted version |
| `ERP-CRM-ANLT-001` | Analytics | Segmentation, churn and lifetime value | Documented metric definitions; tenant-scoped aggregates |

## 2. Cross-domain requirements

- **Tenant isolation** (`ERP-XD-001`): every execution path—HTTP request, background job, scheduled task, outbox consumer, webhook/callback, report/export and administrative action—resolves an immutable `tenant_id` (and `legal_entity_id` where applicable) from verified, persisted source data; client-supplied headers are never trusted. Workers set the same database session/RLS context as API roles before querying. Caches, queues, rate-limit buckets, search indexes and temporary files are tenant-keyed. Per-tenant quotas prevent noisy-neighbor exhaustion; cross-tenant access fails closed and is tested.
- **RLS enforcement (per ADR-009)** (`ERP-XD-008`): every tenant-owned table has non-null `tenant_id` (and `legal_entity_id` where applicable) with PostgreSQL RLS enabled and forced; transaction-local context is set from verified identity; runtime role is non-owner, non-superuser and lacks `BYPASSRLS`; repositories also scope by tenant. CI verifies RLS catalog coverage and runs negative cross-tenant tests across API, workers, reports and exports. Any RLS exception requires an ADR with an expiry date and compensating test coverage.
- **Organization and legal entity** (`ERP-XD-009`): hierarchy is Tenant → Legal Entity → Business Unit/Plant/Warehouse. Every financial, inventory, payroll and tax record is scoped to a legal entity; tenant context never substitutes for legal-entity context. Each legal entity has its own chart-of-accounts mapping, fiscal calendar, functional currency, tax registration and document number series. Intercompany transactions generate due-to/due-from postings and reconcile in consolidation; consolidation supports multi-entity trial balances, closing/average-rate translation, eliminations, minority interests and an audit trail.
- **Shared reference data** (`ERP-XD-010`): effective-dated, versioned reference data scoped to tenant or legal entity with maker-checker and audit—units of measure with conversion factors and rounding; currencies with ISO 4217 minor units; FX rates by rate type, source and effective date with revaluation rules; tax codes, rates, jurisdictions, exemptions and inclusive/exclusive pricing; document number series per legal entity/document type/fiscal year with transactional allocation and void rules. Monetary records retain transaction, functional and reporting currency amounts; FX gains/losses and period-end revaluation post per policy.
- **Fiscal period and close** (`ERP-XD-011`): one fiscal calendar per legal entity with period transitions: Future → Open → Closing → Closed; Closed → Reopened-with-approval → Open; Closed → Permanently Closed. Reopening requires dual approval, a reason and an audit event; close checklist with tasks, owners, dependencies and evidence; subledger close gates (AR, AP, Inventory, Fixed Assets, Payroll) precede GL close; posting validates period and module status and rejects closed-period postings; close produces immutable snapshots; reopen requires dual approval, reason and audited adjusting entries; year-end carry-forward and opening balances are controlled and reconciled.
- **RBAC** (`ERP-XD-002`): granular permission codes, least privilege, role assignment scoped to tenant, and segregation of duties for sensitive approvals.
- **Audit** (`ERP-XD-003`): append-only audit events with hash chaining or WORM and restricted read access (audit reads are themselves audited). Mandatory events include authentication, authorization denials, role/permission changes, break-glass, master-data changes, financial postings/reversals, period close/reopen, exports/downloads, consent changes and configuration changes. Record actor, impersonator, tenant, legal entity, action, entity ID, request ID, IP/user agent, timestamp, and allowlisted before/after metadata with secret/PII redaction.
- **Approval and workflow** (`ERP-XD-004`): all multi-step lifecycles run on a shared versioned state-machine engine. Definitions are effective-dated and pinned per instance; transitions enforce guards, permissions and segregation of duties; every transition writes append-only history (actor, timestamp, request ID, before/after state). Maintain an approval matrix by action and value threshold; requester and approver must be distinct; approvals expire, rejections/overrides require a comment, SLA breaches escalate, and delegation is time-boxed and audited.
- **Transactional outbox and consistency** (`ERP-XD-012`): domain state and integration events commit in the same PostgreSQL transaction; dispatcher delivers at-least-once with bounded retries, backoff, dead-letter queue and controlled replay; consumers are idempotent per event ID and order per aggregate key. Event schemas are versioned and contract-tested; outbox backlog/lag is monitored and poison messages have an operator runbook. No distributed transaction coordinator is introduced.
- **Idempotency** (`ERP-XD-005`): `Idempotency-Key` is required on unsafe endpoints; key scope is tenant + authenticated actor + route. Store request hash, in-flight/completed state and original response. Same key + same hash replays the original response; same key + different hash returns 409; concurrent duplicates either wait or return 409. Retain keys for at least 24 hours (7 days for financial mutations, proposed). External side effects dispatch through the outbox; keys are never reused across routes.
- **API contract** (`ERP-XD-013`): URI versioning (`/api/v1`) with documented deprecation (≥ 180 days and one prior minor release); cursor pagination with stable ordering, default page size 50 and maximum 200; rate limits per tenant/user/endpoint with standard 429, `Retry-After` and limit headers; OpenAPI is the contract source of truth; uniform error envelope with stable codes and request ID; `ETag`/`If-Match` optimistic concurrency on mutable resources; long-running operations return 202 plus a job resource.
- **Observability** (`ERP-XD-014`): structured logs, metrics and traces carry request ID, route, status and latency; secrets and PII are prohibited in logs; dashboards cover RED/USE metrics, per-tenant latency/error views, outbox lag, queue depth and database saturation; SLO burn alerts and paging runbooks exist. Operational telemetry is separated from the business audit trail with defined retention and access.
- **Security operations** (`ERP-XD-015`): secrets in a secret manager with workload identity and rotation ≤ 90 days; SBOM, dependency/image scanning and signed artifacts with critical/high findings blocking release; remediation SLAs (critical 7 days, high 30 days); file uploads enforce allowlist, size limits, malware scanning, quarantine and signed short-lived downloads; break-glass/support access is just-in-time (≤ 60 minutes), ticket-linked, MFA-protected and fully audited, with no standing cross-tenant administrator.
- **Localization** (`ERP-XD-006`): explicit tenant timezone, locale, and currency. Each legal entity has a functional currency; MMK is the default for Myanmar entities and is not a hard-coded global assumption. Reporting currency is set per consolidation.
- **Privacy** (`ERP-XD-007`): data minimization, retention/deletion policy, export, and lawful processing workflows for personal data. Financial/audit retention obligations take precedence where applicable and must be legally reviewed. Until the retention decision (D4) is approved, financial, audit and payroll records are not hard-deleted; deletion requests use a legal-review workflow with soft-delete/tombstone and restricted access, and legal hold suspends deletion.

## 3. Non-functional requirements and measurable acceptance

| ID | Area | Target | Qualification method |
|---|---|---|---|
| `ERP-NFR-001` | API latency | p95 ≤ 200 ms and p99 ≤ 500 ms for standard operations—single-record read by ID, paginated list (≤ 50 items), single-entity create/update with ≤ 10 KB JSON—measured server-side at ingress, warm cache, reference dataset at sizing volume, ≤ 1% error rate; external provider latency excluded; reports, exports and bulk operations governed separately | Load test with dataset, hardware, pool size and concurrency recorded |
| `ERP-NFR-002` | Throughput / concurrency | Sustain 100 req/s mixed (80% read / 20% write) and 200 concurrent authenticated sessions per reference deployment with zero lost updates and zero cross-tenant leakage; include a hot-tenant/noisy-neighbor test (proposed baseline; confirm in capacity model) | Parallel API and PostgreSQL tests using runtime role; race assertions; load test recording hardware, pool size, dataset and duration |
| `ERP-NFR-011` | Availability / SLO | API monthly availability ≥ 99.9% per region; alerts on error-budget burn | Synthetic probes, request-level SLO metrics, incident and maintenance records reviewed monthly |
| `ERP-NFR-012` | Recovery and backup | Core OLTP: RTO ≤ 4 hours, RPO ≤ 15 minutes via point-in-time recovery. Reporting/analytics: RTO ≤ 24 hours, RPO ≤ 1 hour. Continuous WAL archiving with PITR, daily incremental and weekly full backups, offsite/cross-region copy, documented retention; backup keys separate from primary | Quarterly restore drill with measured restore time and data-gap evidence; annual full failover/regional DR exercise |
| `ERP-NFR-013` | Reference sizing | Approved capacity model states tenants, legal entities, users/sessions, SKUs/locations, open orders, transactions and journal lines per year, documents/attachments and audit/event volumes with 3-year growth; tests run at 1× and 2× reference volume | Versioned dataset generator; performance results recorded with hardware and parameters |
| `ERP-NFR-003` | Horizontal scale | Stateless API replicas; workers independently scalable; publish lag p95 ≤ 5 s, p99 ≤ 30 s | Multi-replica staging test; verify idempotency, outbox lag and shared DB correctness |
| `ERP-NFR-004` | Database | Query plans reviewed for tables above 1M rows; no sequential scan on tenant tables above 1M rows; tenant-leading indexes where applicable; bounded connection pools; `statement_timeout` 30 s API / 5 min jobs; `lock_timeout` 5 s | EXPLAIN (ANALYZE, BUFFERS) on reference data, CI plan-regression check, pool saturation and lock-contention reports |
| `ERP-NFR-005` | Transport | TLS 1.3 mandatory at public ingress and for service-to-service/database connections where supported; TLS 1.2 only for named external integrations or managed-service constraints with a time-boxed approved exception; plaintext prohibited; HSTS ≥ 1 year; certificates ≤ 90 days with automated renewal | Configuration scan, TLS tests and exception register review |
| `ERP-NFR-006` | At rest | AES-256 at rest for database, volumes, backups, object storage and logs with tenant data via KMS-managed keys; envelope encryption for sensitive fields (e.g. bank details, tax IDs); separate keys per environment/data class; rotation ≤ 365 days; key use logged | Configuration evidence, rotation log, decrypt-old-version test, restore test |
| `ERP-NFR-007` | Authentication | OIDC authorization-code + PKCE; asymmetric signed access tokens (RS256/ES256 allowlist, `alg=none` rejected), max lifetime ≤ 15 minutes, clock skew ≤ 60 s; validate `iss`, `aud`, `exp`, `nbf`, `jti`; JWKS cached ≤ 15 min, key-rotation overlap ≥ 2× token lifetime; refresh lifecycle and revocation owned by the OIDC provider; no local password/refresh-token implementation | Negative token tests, expired/revoked token tests, JWKS rotation test |
| `ERP-NFR-008` | Authorization | Tenant-scoped RBAC and explicit permission checks; defense-in-depth PostgreSQL RLS on all tenant-owned tables (forced), non-owner/NOBYPASSRLS runtime role, transaction-local context; exceptions require an ADR with expiry | Cross-tenant negative tests against every tenant-owned table, RLS policy coverage report, insufficient-permission tests, exception register |
| `ERP-NFR-009` | Audit | Append-only, tamper-resistant business audit trail with hash chaining or WORM; mandatory event set and redacted before/after metadata; audit reads themselves audited | Database privilege/trigger tests, integrity checks in CI/staging, audit completeness assertions |
| `ERP-NFR-010` | Compliance | Compliance obligations determined per market/tenant/legal entity and recorded in a compliance register owned by [CISO/DPO], reviewed at least annually; control mapping to ISO/IEC 27001:2022 Annex A and SOC 2 Trust Services Criteria; GDPR/UK GDPR and local privacy law apply where relevant; evidence collected continuously, controls tested quarterly, independent assessment/penetration test annually; data residency and cross-border transfers documented per tenant; no certification claim until a report is issued | Control mapping register, evidence samples, assessment report |

Targets are requirements, not current measured results. Record baseline and percentile methodology before reporting conformance. An NFR verification matrix maps each NFR to test type, environment, dataset/profile, tool, pass threshold, evidence location and owner; performance tests run in production-parity staging with synthetic multi-tenant data and baselines compared on each regression run.

## 4. Explicit non-goals until separately approved

- No microservice split or distributed transaction coordinator.
- No local password or refresh-token implementation that duplicates the selected OIDC provider.
- No production migration, deployment, secret change, or live infrastructure mutation through this scope document.
- No selection of inventory costing, payroll tax jurisdiction, depreciation method, or legal retention schedule without business and jurisdictional decisions (tracked as decision gates in §6).
- No claim of GDPR/SOC 2/ISO certification from code changes alone.

## 4.1 Delivery phases and v0.1.0 boundary

The ERP Implementation Roadmap remains the single authority for implementation status, sequencing, blockers and release gates. This section defines scope boundaries only; it does not assert that a listed capability is complete.

- **MVP v0.1.0 qualification scope:** tenant identity and forced-RLS controls; core master data; inventory movements and balances; procurement and sales lifecycle slices; POS; finance posting/settlement slices; audit and idempotency; transactional outbox; authenticated API/UI paths; operational health, backup/recovery and staging qualification. Each slice must meet its roadmap acceptance criteria before it is called accepted.
- **Post-MVP phases:** full HCM/payroll and jurisdictional compliance; manufacturing/MRP (BOM, capacity, work orders, WIP and variance costing); broad CRM (campaigns, pipeline automation and analytics); advanced planning; and full legal-entity/intercompany/consolidation, multi-currency and tax capabilities where their blocking decisions remain open.
- **Cross-cutting gates:** tenant isolation, financial integrity, authorization, auditability, data recovery and release provenance are not deferred merely because a domain capability is phased later.

A capability appearing in the functional catalogue is a target requirement, not evidence that it belongs in v0.1.0 or is already implemented. Roadmap status and exact-head test evidence govern acceptance.

## 5. Shared platform domains

### 5.1. Legal entity and multi-company

| Capability | Required behavior | Key controls |
|---|---|---|
| Legal entity registry | Each tenant owns 1..n legal entities with code, functional currency, tax jurisdiction, tax IDs, fiscal calendar, ownership hierarchy and status | Entity code immutable after first posting; hierarchy cycle check; entity-scoped permissions |
| Entity scoping | Every financial document and posting carries `legal_entity_id`; reports default to the caller's permitted entities | Cross-entity reads need explicit permission; no query without entity predicate on entity-owned tables |
| Intercompany transactions | Counterparty entity, intercompany partner accounts, mirrored document pair sharing an intercompany group ID; due-to/due-from must net to zero | Both sides post in open periods or transaction is rejected/queued; reconciliation report; settlement and elimination flags |
| Consolidation | Consolidation group with ownership percentages; translation (closing rate for balance sheet, average for P&L); minority interest; eliminations; versioned, approved consolidation run; entity-to-group account mapping | Consolidated statements produced only from an approved run; run snapshot immutable; rerun creates a new version |
| Chart of accounts scoping | Shared or entity-specific accounts; tenant-defined segments; mapping to group accounts | Account deactivation blocked while open balances or unposted lines exist |
| Fiscal calendars | Per-entity calendar (12 or 13 periods, calendar or 4-4-5); posting dates validated against the posting entity's calendar | Period boundaries immutable once any period is open; intercompany date valid in both calendars |

### 5.2. Multi-currency and tax

| Capability | Required behavior | Key controls |
|---|---|---|
| Currency model | ISO 4217 master with minor units and rounding; tenant default currency; transaction, functional (entity) and reporting currencies stored distinctly | MMK is the deployment default only; rounding mode (half-up/banker's) per tenant policy record; posted functional amounts never recalculated |
| FX rates | Rate types (spot, average, closing, historical) with source, effective date, precision and approval; lookup by tenant, pair, type and date | Rates immutable/versioned; missing or stale rate blocks posting; rate import audited |
| Revaluation | Period-end revaluation of monetary items (AP/AR, bank, intercompany) into unrealized gain/loss accounts; reversal on next open period per policy | Versioned run, recomputable, auditable; no manual override of run output without adjusting journal |
| Settlement FX | Realized gain/loss on settlement allocated to the invoice/receipt; rounding residual account | No repost to closed periods; corrections via reversal and adjustment |
| Tax engine | Effective-dated tax codes linked to jurisdictions; inclusive/exclusive basis; line or document rounding; compound tax; exemptions with certificate reference; withholding | Tax breakdown stored on the document at calculation time; rate changes never mutate posted tax |
| Tax reporting | Jurisdiction return extracts (e.g., VAT output/input, withholding remittances), filing periods, GL tax-account reconciliation | Tenant default jurisdiction and registration numbers are explicit config, not inferred |

### 5.3. Fiscal period and close management

| Capability | Required behavior | Key controls |
|---|---|---|
| Period transitions | Future → Open → Closing → Closed; Closed → Reopened-with-approval → Open; Closed → Permanently Closed, per entity and calendar; Permanently Closed is terminal | Transition requires permission and reason; permanently closed is terminal |
| Cross-module posting rules | One shared posting guard used by GL, AP/AR, inventory, payroll and fixed assets; late postings rejected by default, or allowed into a designated adjustment period when policy enables it | Configurable rule table per module; late-posted entries flagged `adjustment`; no module writes journals directly |
| Close checklist | Versioned task list per module with owner role, dependency and blocking flag; evidence attachment | Close cannot complete while blocking tasks are open; checklist snapshot retained with the close record |
| Subledger reconciliation | AP/AR, inventory, fixed assets and tax subledgers reconciled to GL control accounts before close | Variance above tolerance blocks close or requires approved exception |
| Reopen controls | Reopen only the most recent closed period, within a configured window, with reason and approver distinct from the closer; reopening re-triggers dependent reports and consolidation | Audit event; dependencies re-run; permanently closed periods cannot reopen |
| Concurrency | Period close and reopen serialize against in-flight postings atomically | Transactional lock on period row; no posting may land after close commits |

### 5.4. Shared reference data and numbering

| Capability | Required behavior | Key controls |
|---|---|---|
| Units of measure | UoM classes (mass, length, volume, time, count), base unit per class, effective-dated conversion factors, item-specific conversions | No cross-class conversion; precision and rounding policy stored per UoM |
| Reference data governance | Currency, tax code, payment terms, incoterms, country and rate tables each have an owner role, approval requirement where financial and effective dating | Deactivate, never hard delete; consumers subscribe to versioned change events |
| Document numbering | Sequences per tenant, entity, document type, fiscal year and optional location; display format; gapless or gap-tolerant mode chosen per document type | Allocation is atomic under concurrency; numbers never reused; void retains number |
| Master data | Canonical customer, supplier, item and employee record with entity-scoped extensions; duplicate detection on create | Merge preserves audit redirect; no destructive delete where transactions exist |
| Change propagation | Reference data changes emit versioned events; caches keyed by tenant and version | Consumers tolerate out-of-order events and refetch on version gap |

### 5.5. Workflow and state-machine engine

| Capability | Required behavior | Key controls |
|---|---|---|
| Definitions | Versioned process definitions (states, transitions, guards, approver rules) per tenant and document type | Drafts do not affect running instances; published definitions immutable; in-flight migration path defined before publish |
| Transitions | Explicit commands with guards on permission and current state; optimistic version check; side effects only via outbox events | Invalid transition returns a stable error code, not a partial write |
| Approvals | Amount bands, role and user rules, delegation, dual control; requester/approver separation enforced; SoD conflict matrix per tenant | Approver resolution and policy version recorded on each decision |
| Delegation, escalation, SLA | Time-bound delegations; SLA timers in tenant timezone and business calendar; reminder and escalation ladder to a role | Delegation is audited; escalation does not bypass permission checks |
| History | Append-only transition events (actor, from, to, reason, timestamp, request ID); current state is a projection rebuildable from history | No update/delete paths; cancellation and rejection are recorded transitions |

### 5.6. Internal integration and consistency

| Capability | Required behavior | Key controls |
|---|---|---|
| Module boundaries | Each module owns its tables; other modules read via published service interfaces or events; shared kernel limited to tenancy, identity and reference data | No cross-module writes; dependency direction enforced by CI check |
| Transactional outbox | Domain write and event insert share one database transaction; relay publishes at least once | Event carries ID, tenant ID, aggregate type/version, occurred-at, correlation ID |
| Idempotent consumers | Deduplicate by event ID; apply in aggregate-version order; reject stale versions | Duplicate delivery is a no-op; poison messages go to a DLQ with replay tooling and alerting |
| Eventual consistency | Publish lag target p95 ≤ 5 s, p99 ≤ 30 s; read-your-writes handled by explicit synchronous reads where the UI requires it | Atomic invariants stay inside one module transaction; no distributed transactions |
| Background workers and schedulers | Job records store tenant context; workers set tenant scope per job and isolate failures per tenant | Retries are bounded and idempotent; one tenant's failure cannot abort a batch |
| Inbound webhooks | Signature and timestamp verification, replay window, idempotency key, tenant resolved from verified credential | Replay and duplicate tests; raw secrets/signatures never logged |

### 5.7. Observability and API governance

| Capability | Required behavior | Key controls |
|---|---|---|
| Structured logging | JSON logs with request ID, trace ID, tenant ID, actor ID, route, status and latency; correlation carried into workers and outbound calls | No passwords, tokens, full PII or card-like data; automated log-redaction test |
| Metrics and alerting | Per-route and per-module latency/error/rate; DB pool saturation, outbox lag, queue depth, DLQ count, failed jobs | Alert thresholds tied to §3 SLOs; on-call runbook per alert |
| Tracing | W3C `traceparent` propagated inbound and outbound; spans for DB, outbox relay and external HTTP | At least 10% head sampling, 100% for errors |
| Rate limiting | Token bucket per tenant and route class; defaults: 600 req/min general, 60 req/min auth-sensitive, 10 req/min bulk/export; overridable per tenant plan | `429` with `Retry-After`; limits documented in OpenAPI |
| Pagination and list bounds | Cursor pagination default, page size default 50, max 200; stable order by `(created_at, id)`; total count opt-in | No unbounded list endpoints; timeout on excessive range scans |
| Export limits | Synchronous export ≤ 10,000 rows and ≤ 30 s; larger requests become async jobs with an expiring signed download URL | Export audit event with actor, filter and row count |
| Versioning and deprecation | `/api/v1` path version; additive changes only within a major version; deprecation headers and sunset window ≥ 180 days; OpenAPI diff gated in CI | Breaking change requires a new major version |
| Error contract | RFC 9457 `problem+json` with `type`, `title`, `status`, `detail`, stable `code`, `request_id` and field errors | No stack traces; contract tested per route |

### 5.8. Security hygiene

| Capability | Required behavior | Key controls |
|---|---|---|
| Secrets management | Secrets loaded at runtime from managed secret store/KMS; per-environment and per-workload credentials; short-lived database credentials | Secret scanning in CI; rotation runbook; no secrets in images, env files or logs |
| Keys and encryption | KMS-managed customer keys for DB, volumes, backups and object storage; envelope encryption for sensitive fields such as bank details and tax IDs; key IDs/versions stored with ciphertext | Automatic rotation ≤ 365 days; old versions decrypt during rotation; KMS access logged |
| Least-privilege identities | Separate identities for API, worker, relay, migration and reporting; distinct database roles: runtime (no DDL), read-only reporting, migration; no superuser at runtime | Permission review each release; runtime role cannot disable audit or RLS |
| Break-glass access | Named emergency role, time-bound elevation ≤ 60 minutes, approval or post-hoc review within 24 hours, full session audit, alert on activation | Quarterly access review; credentials rotated after use |
| Dependency and supply chain | Lockfiles, SCA on every pull request and daily, critical/high findings block release unless documented exception, CycloneDX SBOM per release, image scanning and build provenance | Exception expires within 30 days with named owner |
| File uploads | Size cap (25 MB default), allowlist with MIME and magic-byte validation, antivirus scan, random object keys, storage outside webroot, no execution, short-lived signed URLs, per-tenant quota | Filename sanitized; upload/download audited; rejected files never persisted to main storage |

### 5.9. Data volume, reporting and exports

| Capability | Required behavior | Key controls |
|---|---|---|
| Reference dataset | Test dataset with 50 legal entities, 100k items, 1M customers, 10M GL lines, 100M stock movements; platform regression at 500 active tenants | Dataset generator versioned; performance results recorded with hardware and parameters |
| Async report/export jobs | Requests beyond §5.7 thresholds queue per tenant with priority, progress, cancel and resume; snapshot `as_of` time and parameters | Result encrypted, expires after 7 days, download audited; tenant cannot starve others through concurrency caps |
| Read models | Reporting and analytics served from projections built from domain events, never from long OLTP scans; rebuildable from event log | Staleness timestamp on each projection; no writes back to OLTP; tenant filter applied at build time |
| Retention and archival | Large tables partitioned by period or month; closed years archived to cold storage; configurable retention per record class with legal hold override | Deletion jobs audited; legal hold blocks purge; retention defaults require legal review (§6) |

## 6. Blocking decisions register

Affected requirements remain Draft and cannot be marked Verified until the decision is recorded in an ADR and approved by the named owner.

| ID | Decision needed | Domains blocked until decided | Owner role | Decision criteria |
|---|---|---|---|---|
| D1 | Inventory costing method (FIFO, weighted average, standard) | Inventory valuation, COGS, manufacturing costing, margin reporting | Finance Controller | Statutory/tax acceptability, volume of movements, variance policy, migration effort |
| D2 | Payroll tax jurisdictions, statutory tables and filing calendar | Payroll calculation, payslips, tax remittance reporting, HCM compliance | Head of Payroll with Tax Director | Operating jurisdictions, register of statutory updates, liability and audit exposure |
| D3 | Depreciation method, useful-life bands and component policy | Fixed Assets schedules, disposal and GL postings, tax depreciation reports | Finance Controller | Accounting standard, tax rules, asset class population |
| D4 | Legal retention schedule and statutory archive locations | Document retention, purge jobs, audit trail retention, privacy deletion, archival | Legal counsel | Per-jurisdiction statutes, litigation hold practice, data residency |
| D5 | Consolidation translation/elimination policy and minority-interest treatment | Consolidation runs, intercompany eliminations, group reporting | Group Finance Controller | Ownership structure, reporting standards, audit materiality |
| D6 | FX rate sources, approved rate types, stale-rate tolerance and revaluation policy | Multi-currency transactions, settlement FX, period-end revaluation and FX reporting | Finance Controller with Treasury Lead | Approved providers, rate freshness, source hierarchy, accounting treatment, rounding and auditability |
| D7 | Fiscal calendar model and adjustment-period policy | Period tables, posting guards, close checklist, reporting comparatives | Finance Controller | Entity calendars, statutory deadlines, system complexity |
| D8 | Tax rounding level, compound tax and e-invoicing requirements | Tax engine, invoice output, jurisdiction integrations | Tax Director | Jurisdiction rules, invoice clearance mandates, reconciliation effort |
| D9 | Approval thresholds and segregation-of-duties matrix across entities | Approval workflows for AP, procurement, payroll, journals | Internal Control lead | Materiality, org design, audit findings |
| D10 | Gapless vs gap-tolerant numbering by document type and statutory sequences | Document numbering service and audit reporting | Compliance lead | Statutory requirement per jurisdiction, throughput, exception handling |
| D11 | Entity structure and jurisdictions in initial deployment | Legal entity setup, tax, payroll, consolidation, localization | Programme owner with CFO | Business scope, licensing, operational readiness |
| D12 | Primary and backup regions for data residency | Infrastructure, backup, DR, tenancy onboarding | Platform owner with Legal | Residency obligations, latency, cost |

> Shared-platform requirements are incorporated in §5 of this baseline; `ERP-REQUIREMENTS-PROPOSED-SECTIONS.md` is retained as supporting design history, not an unaccepted source of requirements. Requirement-ID and traceability conventions are in `ERP-REQUIREMENTS-ID-SCHEME.md`; prioritized edits are in `ERP-REQUIREMENTS-EDIT-LIST.md`; domain gaps are in `ERP-REQUIREMENTS-GAP-REGISTER.md`; repo-evidence conformance is in `ERP-REQUIREMENTS-CONFORMANCE-NOTES.md`.

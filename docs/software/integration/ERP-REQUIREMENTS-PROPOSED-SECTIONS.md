# Proposed additions to ERP-DOMAIN-REQUIREMENTS (draft)

> Historical working draft. Its shared-platform requirements have been reconciled into
> §5 of `ERP-DOMAIN-REQUIREMENTS.md` for Draft v1.1. This file is retained for design history
> only and is not an independent or competing requirements baseline.
> ADR-009 / AGENTS.md already require PostgreSQL RLS with forced tenant tables and non-owner
> NOBYPASSRLS runtime roles. Existing accounting-period, UOM, branch and outbox capabilities
> must be treated as current implementation evidence, not automatically as new scope.

## 5. Legal entity and multi-company

| Capability | Required behavior | Key controls |
|---|---|---|
| Legal entity registry | Each tenant owns 1..n legal entities with code, functional currency, tax jurisdiction, tax IDs, fiscal calendar, ownership hierarchy and status | Entity code immutable after first posting; hierarchy cycle check; entity-scoped permissions |
| Entity scoping | Every financial document and posting carries `legal_entity_id`; reports default to the caller's permitted entities | Cross-entity reads need explicit permission; no query without entity predicate on entity-owned tables |
| Intercompany transactions | Counterparty entity, intercompany partner accounts, mirrored document pair sharing an intercompany group ID; due-to/due-from must net to zero | Both sides post in open periods or transaction is rejected/queued; reconciliation report; settlement and elimination flags |
| Consolidation | Consolidation group with ownership percentages; translation (closing rate for balance sheet, average for P&L); minority interest; eliminations; versioned, approved consolidation run; entity-to-group account mapping | Consolidated statements produced only from an approved run; run snapshot immutable; rerun creates a new version |
| Chart of accounts scoping | Shared or entity-specific accounts; tenant-defined segments; mapping to group accounts | Account deactivation blocked while open balances or unposted lines exist |
| Fiscal calendars | Per-entity calendar (12 or 13 periods, calendar or 4-4-5); posting dates validated against the posting entity's calendar | Period boundaries immutable once any period is open; intercompany date valid in both calendars |

## 6. Multi-currency and tax

| Capability | Required behavior | Key controls |
|---|---|---|
| Currency model | ISO 4217 master with minor units and rounding; tenant default currency; transaction, functional (entity) and reporting currencies stored distinctly | MMK is the deployment default only; rounding mode (half-up/banker's) per tenant policy record; posted functional amounts never recalculated |
| FX rates | Rate types (spot, average, closing, historical) with source, effective date, precision and approval; lookup by tenant, pair, type and date | Rates immutable/versioned; missing or stale rate blocks posting; rate import audited |
| Revaluation | Period-end revaluation of monetary items (AP/AR, bank, intercompany) into unrealized gain/loss accounts; reversal on next open period per policy | Versioned run, recomputable, auditable; no manual override of run output without adjusting journal |
| Settlement FX | Realized gain/loss on settlement allocated to the invoice/receipt; rounding residual account | No repost to closed periods; corrections via reversal and adjustment |
| Tax engine | Effective-dated tax codes linked to jurisdictions; inclusive/exclusive basis; line or document rounding; compound tax; exemptions with certificate reference; withholding | Tax breakdown stored on the document at calculation time; rate changes never mutate posted tax |
| Tax reporting | Jurisdiction return extracts (e.g., VAT output/input, withholding remittances), filing periods, GL tax-account reconciliation | Tenant default jurisdiction and registration numbers are explicit config, not inferred |

## 7. Fiscal period and close management

| Capability | Required behavior | Key controls |
|---|---|---|
| Period states | Future → Open → Closed → Permanently Closed, per entity and calendar; optional soft-close blocking selected modules | Transition requires permission and reason; permanently closed is terminal |
| Cross-module posting rules | One shared posting guard used by GL, AP/AR, inventory, payroll and fixed assets; late postings rejected by default, or allowed into a designated adjustment period when policy enables it | Configurable rule table per module; late-posted entries flagged `adjustment`; no module writes journals directly |
| Close checklist | Versioned task list per module with owner role, dependency and blocking flag; evidence attachment | Close cannot complete while blocking tasks are open; checklist snapshot retained with the close record |
| Subledger reconciliation | AP/AR, inventory, fixed assets and tax subledgers reconciled to GL control accounts before close | Variance above tolerance blocks close or requires approved exception |
| Reopen controls | Reopen only the most recent closed period, within a configured window, with reason and approver distinct from the closer; reopening re-triggers dependent reports and consolidation | Audit event; dependencies re-run; permanently closed periods cannot reopen |
| Concurrency | Period close and reopen serialize against in-flight postings atomically | Transactional lock on period row; no posting may land after close commits |

## 8. Shared reference data and numbering

| Capability | Required behavior | Key controls |
|---|---|---|
| Units of measure | UoM classes (mass, length, volume, time, count), base unit per class, effective-dated conversion factors, item-specific conversions | No cross-class conversion; precision and rounding policy stored per UoM |
| Reference data governance | Currency, tax code, payment terms, incoterms, country and rate tables each have an owner role, approval requirement where financial and effective dating | Deactivate, never hard delete; consumers subscribe to versioned change events |
| Document numbering | Sequences per tenant, entity, document type, fiscal year and optional location; display format; gapless or gap-tolerant mode chosen per document type | Allocation is atomic under concurrency; numbers never reused; void retains number |
| Master data | Canonical customer, supplier, item and employee record with entity-scoped extensions; duplicate detection on create | Merge preserves audit redirect; no destructive delete where transactions exist |
| Change propagation | Reference data changes emit versioned events; caches keyed by tenant and version | Consumers tolerate out-of-order events and refetch on version gap |

## 9. Workflow and state-machine engine

| Capability | Required behavior | Key controls |
|---|---|---|
| Definitions | Versioned process definitions (states, transitions, guards, approver rules) per tenant and document type | Drafts do not affect running instances; published definitions immutable; in-flight migration path defined before publish |
| Transitions | Explicit commands with guards on permission and current state; optimistic version check; side effects only via outbox events | Invalid transition returns a stable error code, not a partial write |
| Approvals | Amount bands, role and user rules, delegation, dual control; requester/approver separation enforced; SoD conflict matrix per tenant | Approver resolution and policy version recorded on each decision |
| Delegation, escalation, SLA | Time-bound delegations; SLA timers in tenant timezone and business calendar; reminder and escalation ladder to a role | Delegation is audited; escalation does not bypass permission checks |
| History | Append-only transition events (actor, from, to, reason, timestamp, request ID); current state is a projection rebuildable from history | No update/delete paths; cancellation and rejection are recorded transitions |

## 10. Internal integration and consistency

| Capability | Required behavior | Key controls |
|---|---|---|
| Module boundaries | Each module owns its tables; other modules read via published service interfaces or events; shared kernel limited to tenancy, identity and reference data | No cross-module writes; dependency direction enforced by CI check |
| Transactional outbox | Domain write and event insert share one database transaction; relay publishes at least once | Event carries ID, tenant ID, aggregate type/version, occurred-at, correlation ID |
| Idempotent consumers | Deduplicate by event ID; apply in aggregate-version order; reject stale versions | Duplicate delivery is a no-op; poison messages go to a DLQ with replay tooling and alerting |
| Eventual consistency | Publish lag target p95 ≤ 5 s, p99 ≤ 30 s; read-your-writes handled by explicit synchronous reads where the UI requires it | Atomic invariants stay inside one module transaction; no distributed transactions |
| Background workers and schedulers | Job records store tenant context; workers set tenant scope per job and isolate failures per tenant | Retries are bounded and idempotent; one tenant's failure cannot abort a batch |
| Inbound webhooks | Signature and timestamp verification, replay window, idempotency key, tenant resolved from verified credential | Replay and duplicate tests; raw secrets/signatures never logged |

## 11. Observability and API governance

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

## 12. Security hygiene

| Capability | Required behavior | Key controls |
|---|---|---|
| Secrets management | Secrets loaded at runtime from managed secret store/KMS; per-environment and per-workload credentials; short-lived database credentials | Secret scanning in CI; rotation runbook; no secrets in images, env files or logs |
| Keys and encryption | KMS-managed customer keys for DB, volumes, backups and object storage; envelope encryption for sensitive fields such as bank details and tax IDs; key IDs/versions stored with ciphertext | Automatic rotation ≤ 365 days; old versions decrypt during rotation; KMS access logged |
| Least-privilege identities | Separate identities for API, worker, relay, migration and reporting; distinct database roles: runtime (no DDL), read-only reporting, migration; no superuser at runtime | Permission review each release; runtime role cannot disable audit or RLS |
| Break-glass access | Named emergency role, time-bound elevation ≤ 4 hours, approval or post-hoc review within 24 hours, full session audit, alert on activation | Quarterly access review; credentials rotated after use |
| Dependency and supply chain | Lockfiles, SCA on every pull request and daily, critical/high findings block release unless documented exception, CycloneDX SBOM per release, image scanning and build provenance | Exception expires within 30 days with named owner |
| File uploads | Size cap (25 MB default), allowlist with MIME and magic-byte validation, antivirus scan, random object keys, storage outside webroot, no execution, short-lived signed URLs, per-tenant quota | Filename sanitized; upload/download audited; rejected files never persisted to main storage |

## 13. Data volume, reporting and exports

| Capability | Required behavior | Key controls |
|---|---|---|
| Reference dataset | Test dataset with 50 legal entities, 100k items, 1M customers, 10M GL lines, 100M stock movements; platform regression at 500 active tenants | Dataset generator versioned; performance results recorded with hardware and parameters |
| Async report/export jobs | Requests beyond §5.7 thresholds queue per tenant with priority, progress, cancel and resume; snapshot `as_of` time and parameters | Result encrypted, expires after 7 days, download audited; tenant cannot starve others through concurrency caps |
| Read models | Reporting and analytics served from projections built from domain events, never from long OLTP scans; rebuildable from event log | Staleness timestamp on each projection; no writes back to OLTP; tenant filter applied at build time |
| Retention and archival | Large tables partitioned by period or month; closed years archived to cold storage; configurable retention per record class with legal hold override | Deletion jobs audited; legal hold blocks purge; retention defaults require legal review (§14) |

## 14. Blocking decisions register

> Historical note (superseded): the earlier D6 tenant-isolation question was retired after
> ADR-009 settled forced RLS and the non-owner/NOBYPASSRLS runtime role. In Draft v1.1, D6 is
> reassigned to FX rate sources, approved rate types, stale-rate tolerance and revaluation policy.

| ID | Decision needed | Domains blocked until decided | Owner role | Decision criteria |
|---|---|---|---|---|
| D1 | Inventory costing method (FIFO, weighted average, standard) | Inventory valuation, COGS, manufacturing costing, margin reporting | Finance Controller | Statutory/tax acceptability, volume of movements, variance policy, migration effort |
| D2 | Payroll tax jurisdictions, statutory tables and filing calendar | Payroll calculation, payslips, tax remittance reporting, HCM compliance | Head of Payroll with Tax Director | Operating jurisdictions, register of statutory updates, liability and audit exposure |
| D3 | Depreciation method, useful-life bands and component policy | Fixed assets schedules, GL posting, tax depreciation reports | Finance Controller | Accounting standard, tax rules, asset class population |
| D4 | Legal retention schedule and statutory archive locations | Document retention, purge jobs, audit trail retention, privacy deletion | Legal counsel | Per-jurisdiction statutes, litigation hold practice, data residency |
| D5 | Consolidation translation and elimination policy, minority interest treatment | Consolidation runs, intercompany eliminations, group reporting | Group Finance Controller | Ownership structure, reporting standards, audit materiality |
| D7 | Fiscal calendar model and adjustment-period policy | Period tables, posting guards, close checklist, reporting comparatives | Finance Controller | Entity calendars, statutory deadlines, system complexity |
| D8 | Tax rounding level, compound tax and e-invoicing integration requirements | Tax engine, invoice output, jurisdiction integrations | Tax Director | Jurisdiction rules, invoice clearance mandates, reconciliation effort |
| D9 | Approval thresholds and segregation-of-duties matrix across entities | Approval workflows for AP, procurement, payroll, journals | Internal Control lead | Materiality, org design, audit findings |
| D10 | Gapless versus gap-tolerant numbering by document type, and statutory sequences | Document numbering service and audit reporting | Compliance lead | Statutory requirement per jurisdiction, throughput, exception handling |
| D11 | Entity structure and jurisdictions in initial deployment | Legal entity setup, tax, payroll, consolidation, localization | Programme owner with CFO | Business scope, licensing, operational readiness |
| D12 | Primary region and backup region for data residency | Infrastructure, backup, DR, tenancy onboarding | Platform owner with Legal | Residency obligations, latency, cost |

## 15. Replacement and additional rows for §3

| Area | Target | Qualification method |
|---|---|---|
| Availability / SLO | API monthly availability ≥ 99.9% per region; async jobs complete within published SLA for 99.5% of jobs; planned maintenance excluded up to 4 hours/year with 5 business days' notice | Synthetic probes, request-level SLO metrics, incident and maintenance records reviewed monthly |
| Throughput | Sustain 200 read RPS and 50 write RPS per region at §3 p95 latency with representative tenant mix; 2× peak for 30 minutes without error-budget breach | Load test recording hardware, dataset, pool size and tenant mix |
| Concurrency | 200 concurrent authenticated sessions and 25 concurrent writers per tenant on the same document classes with no lost updates, no 5xx above 0.1% and no cross-tenant leakage | Parallel API and database tests with runtime role and race assertions |
| JWT lifetime and validation | Access token TTL ≤ 15 minutes; clock skew tolerance ≤ 60 seconds; algorithm allowlist RS256/ES256 and rejection of `alg=none`; validate `iss`, `aud`, `exp`, `nbf`, `jti`; key rotation via JWKS | Token negative tests, expired/revoked token tests, JWKS rotation test |
| TLS minimums | TLS 1.3 preferred; TLS 1.2 only with AEAD cipher suites; HSTS max-age ≥ 1 year; certificate validity ≤ 90 days with automated renewal; internal service TLS where supported | Configuration scan and certificate inventory evidence |
| Encryption and keys | AES-256 at rest for database, volumes, backups and object storage; sensitive fields envelope-encrypted; KMS key rotation ≤ 365 days; key use logged | Configuration evidence, rotation log, decrypt-old-version test |
| RTO / RPO | Core OLTP: RTO ≤ 4 hours, RPO ≤ 15 minutes via point-in-time recovery. Reporting/analytics: RTO ≤ 24 hours, RPO ≤ 1 hour | Quarterly restore drill; measured restore time and data-gap evidence recorded |
| Backup cadence | Continuous WAL archiving with PITR; daily incremental and weekly full backups; offsite or cross-region copy; 35 daily and 12 monthly restore points; backup keys separate from primary | Backup job logs, restore sample, key separation review |
| Database query plans | Every new or changed query on tables above 1M rows reviewed with `EXPLAIN (ANALYZE, BUFFERS)` on reference data; no sequential scan on tenant tables above 1M rows; tenant-leading indexes where applicable; `statement_timeout` 30 s for API, 5 minutes for jobs; `lock_timeout` 5 s | CI plan-regression check on reference dataset; reviewed plan attached to schema change |
| Compliance mapping | Named Compliance owner; control mapping maintained with evidence links; reviewed every 6 months and on material change; independent assessment annually | Mapping register, evidence samples, assessment report; no certification claim |
| Tenant isolation | PostgreSQL RLS enabled on all tenant-owned tables with transaction-local context set from verified auth; application predicates required as first layer; runtime role cannot bypass RLS; exceptions require an ADR with expiry | Cross-tenant negative tests against every tenant-owned table; RLS policy coverage report; exception register |

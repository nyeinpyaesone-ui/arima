# ERP functional and non-functional requirements

**Product scope:** multi-tenant enterprise operations platform.  
**Implementation architecture:** Rust/Axum modular monolith, PostgreSQL system of record, single Alembic migration lineage.  
**Status:** approved scope baseline; feature status is tracked separately in the implementation roadmap.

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

- Tenant isolation: tenant context is derived from verified identity and database mappings, never trusted from arbitrary request input.
- RBAC: granular permission codes, least privilege, role assignment scoped to tenant, and segregation of duties for sensitive approvals.
- Audit: append-only audit events for create/update/delete and important reads/exports where legally appropriate; record actor, tenant, action, entity, timestamp, request ID, and safe before/after metadata.
- Approval: configurable policy for high-risk actions, with requester/approver separation and immutable decision history.
- Idempotency: retry-safe mutation endpoints with tenant-scoped keys and request hashes.
- Localization: explicit tenant timezone, locale, and currency. MMK is a supported default for this deployment; it is not a hard-coded global assumption.
- Privacy: data minimization, retention/deletion policy, export, and lawful processing workflows for personal data. Financial/audit retention obligations take precedence where applicable and must be legally reviewed.

## 3. Non-functional requirements and measurable acceptance

| Area | Target | Qualification method |
|---|---|---|
| API latency | p95 below 200 ms for defined standard read/write operations under representative load | Load test with dataset, hardware, pool size and concurrency recorded; exclude external provider latency |
| Concurrency | At least 10 concurrent authenticated users without lost updates or cross-tenant leakage | Parallel API and PostgreSQL tests using runtime role |
| Horizontal scale | Stateless API replicas; workers are independently scalable | Multi-replica staging test; verify idempotency and shared DB correctness |
| Database | Query plans, tenant-aware indexes, bounded connection pools, statement/lock timeouts | EXPLAIN (ANALYZE, BUFFERS), pool saturation and lock-contention reports |
| Transport | TLS 1.3 at public ingress and service-to-service boundaries where supported | TLS configuration scan and deployment configuration review |
| At rest | AES-256-equivalent encryption through managed database, volume and backup encryption | Provider configuration evidence and restore test; do not claim application-level encryption unless implemented |
| Authentication | Short-lived signed JWT access tokens; refresh lifecycle owned by configured OIDC provider | JWKS, issuer, audience, expiry, key-rotation and revocation tests |
| Authorization | Tenant-scoped RBAC and explicit permission checks | Negative tests for cross-tenant and insufficient-permission cases |
| Audit | Append-only, tamper-resistant business audit trail | Database privilege/trigger tests and audit completeness assertions |
| Compliance | GDPR, SOC 2 and ISO 27001 control alignment | Control mapping, evidence, policies and independent assessment; this is not a certification claim |

Targets are requirements, not current measured results. Record baseline and percentile methodology before reporting conformance.

## 4. Explicit non-goals until separately approved

- No microservice split or distributed transaction coordinator.
- No local password or refresh-token implementation that duplicates the selected OIDC provider.
- No production migration, deployment, secret change, or live infrastructure mutation through this scope document.
- No selection of inventory costing, payroll tax jurisdiction, depreciation method, or legal retention schedule without business and jurisdictional decisions.
- No claim of GDPR/SOC 2/ISO certification from code changes alone.

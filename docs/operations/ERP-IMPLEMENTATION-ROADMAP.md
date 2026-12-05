# ERP implementation roadmap and acceptance gates

This roadmap turns the ERP requirements into reviewable vertical slices. A capability is not complete because a folder, route stub, schema draft, or document exists.

## Current baseline verified in the repository

- Rust/Axum is the canonical backend target under ADR-008; Python/FastAPI remains the temporary behavioral parity reference.
- PostgreSQL and one Alembic migration lineage are authoritative.
- Tenant identity, OIDC/JWKS, permission resolution, forced RLS, audit and idempotency foundations exist in the current implementation.
- Finance source includes chart of accounts, accounting periods, draft journals and posting. The migration includes finance core tables and accounting-period overlap protection.
- Inventory source includes warehouses, items, receipts, issues, reservations, balances and movements. The migration includes stock movement/reservation structures and database-maintained balances.
- These source implementations still require exact-head CI, Rust compile/Clippy/test, runtime-role integration, API contract, concurrency and recovery qualification. Do not infer production readiness.
- AP, AR, cash reconciliation, fixed assets and budgeting are not established as complete. HCM, full procurement/order/logistics/demand planning, MRP and CRM are not implemented as complete domains.
- Root Dockerfile and Render runtime remain Python parity runtime until Rust parity and explicit cutover approval.

## Delivery sequence

### Phase 0 — Platform and contracts

- [ ] Freeze bounded-context ownership and shared platform contracts.
- [ ] Add machine-readable OpenAPI 3.1 for implemented routes and contract-drift checks.
- [ ] Standardize error envelope, pagination, request/correlation IDs, idempotency and audit metadata.
- [ ] Add transactional outbox schema and dispatcher design before publishing domain events.
- [ ] Define tenant locale/timezone/currency and data-classification policies.
- [ ] Qualify Actions startup/admission; all required CI jobs must run on one exact head SHA.

Exit evidence: contracts validate, CI is inspectable, migration lineage is unbranched, security controls pass.

### Phase 1 — Finance completion

- [ ] GL trial balance and financial statements with reconciliation tests.
- [ ] AP vendor/invoice/payment lifecycle and approval rules.
- [ ] AR customer invoice/receipt/allocation/aging lifecycle.
- [ ] Cash accounts, bank statement import and reconciliation.
- [ ] Fixed asset register, depreciation runs and disposals.
- [ ] Versioned budgets, approvals and variance reporting.
- [ ] Subledger-to-GL reconciliation and reversal/period-close controls.

Exit evidence: database-backed integration tests, balanced journals, idempotent payments, approval/audit trails, and financial reconciliation fixtures.

### Phase 2 — Supply chain

- [ ] Supplier master, requisition, sourcing and purchase-order lifecycle.
- [ ] Goods receiving linked to purchase orders; put-away and warehouse transfers.
- [ ] Sales orders, reservation, picking, packing, shipment and delivery callbacks.
- [ ] Returns, adjustments, lot/serial traceability and UOM conversions.
- [ ] Demand forecast, reorder points and safety stock.
- [ ] Select valuation method through an explicit business ADR before GL inventory valuation.

Exit evidence: concurrency-safe stock ledger, order-to-cash and procure-to-pay traces, valuation reconciliation, and tenant-isolation tests.

### Phase 3 — HCM

- [ ] Employee master, organization and effective-dated employment history.
- [ ] Time, shifts, leave and overtime.
- [ ] Payroll calculation with explicitly selected tax jurisdiction, benefits and pay calendar.
- [ ] Payroll review/approval/finalization and accounting integration.
- [ ] Recruitment, onboarding, performance and learning records.
- [ ] Field-level permissions, privacy/retention and sensitive-data audit.

Exit evidence: deterministic payroll fixtures, dual control, period locks, privacy tests and GL reconciliation.

### Phase 4 — Manufacturing / MRP

- [ ] BOM revisions, routings, work centers and cycle validation.
- [ ] Master schedule, capacity planning and material requirements.
- [ ] Work-order state machine, issue/return, labor capture and completion.
- [ ] Quality inspections, non-conformance and corrective actions.
- [ ] Costing method selection, roll-up and GL variance reconciliation.
- [ ] Preventive maintenance and downtime tracking.

Exit evidence: end-to-end plan-to-produce scenarios, material traceability, quality holds, and cost reconciliation.

### Phase 5 — CRM

- [ ] Customer/contact records and interaction history.
- [ ] Leads, opportunities, pipeline stages and forecast snapshots.
- [ ] Campaigns, consent/preferences and ROI attribution.
- [ ] Cases, SLA timers, escalation and knowledge base.
- [ ] Versioned quotes/proposals, approval and conversion.
- [ ] Segmentation, churn and lifetime-value definitions.

Exit evidence: end-to-end lead-to-cash trace, consent controls, SLA tests and tenant-scoped analytics.

### Phase 6 — Production qualification

- [ ] Rust/Python contract parity and removal plan for legacy runtime only after acceptance.
- [ ] Load test: p95 under 200 ms for agreed standard operations and at least 10 concurrent users.
- [ ] Multi-replica stateless API and worker tests.
- [ ] TLS 1.3, managed AES-256-equivalent at-rest encryption, secrets rotation and backup encryption evidence.
- [ ] Backup/restore rehearsal, disaster recovery objectives and operational runbooks.
- [ ] GDPR/SOC 2/ISO 27001 control mapping and independent assessment.
- [ ] Independent security and accounting review; explicit release approval.

## Required acceptance checklist for every domain slice

1. ADR or documented decision where behavior is policy-dependent.
2. Tenant-scoped schema, constraints, indexes, RLS policies and least-privilege grants.
3. Forward migration plus tested downgrade or documented irreversible migration strategy.
4. Rust application service and Axum routes; no business rule implemented only in the HTTP handler.
5. OpenAPI operation, schemas, examples and stable error semantics.
6. Permission matrix, audit event, idempotency and approval behavior where applicable.
7. Unit, PostgreSQL integration, RLS-negative, concurrency and API contract tests.
8. CI job coverage, Docker/Dev Container reproducibility and migration smoke test.
9. Developer/operator documentation, telemetry, backup and recovery implications.
10. Exact-head test evidence and independent review before merge/release.

## Change safety

Architecture alignment for this delivery stays on the existing PR #11 branch, `ci/fix-core-qualification-runner`, targeting `arima`. Preserve existing policy gates. Do not create a parallel branch. No production service, secret, live database, remote migration target, branch protection, or deployment setting is changed by this roadmap.

# ARIMA ERP — Project Management Plan

**Purpose:** Systematic breakdown of requirement-to-implementation gaps into epics, stories, and tasks with dependencies, priorities, and acceptance criteria. This is the execution layer that operationalizes `ERP-IMPLEMENTATION-ROADMAP.md`.

**Status:** Planning document — not yet executed. All estimates are planning-level; no work has been committed for items marked `PLANNED`.

**Source of truth order:** User-approved scope > Accepted ADRs > This plan > Roadmap > Coding standards > Code.

---

## 1. Requirement Coverage Summary

| Requirement Area | Coverage | Items Implemented | Items Missing/Partial |
|---|---|---|---|
| Finance & Accounting | ~70% | GL, AP, AR, basic budgeting | Fixed assets, cash reconciliation, variance analysis |
| Human Capital Management | 0% | — | All HCM (deferred beyond v0.1.0) |
| Supply Chain Management | ~60% | Inventory, procurement, order management | Logistics, carrier mgmt, demand planning, warehouse put-away/picking |
| Manufacturing (MRP) | 0% | — | All MRM (deferred beyond v0.1.0) |
| CRM | ~20% | Contacts, sales orders | Marketing, customer service, quotes, analytics |
| Non-functional (perf, security, reliability, maintainability) | ~40% | Auth, RBAC, audit, NUMERIC, container registry, CI/CD | SLA, load testing, coverage gate, backup drill, alerting |
| Architecture patterns | ~50% | Modular monolith, outbox, GHCR, GitHub Actions | RabbitMQ (not used — outbox instead), CQRS, OpenTelemetry |

---

## 2. Epic Breakdown

Each epic contains stories, each story contains tasks. Tasks are the atomic unit of work — each must have a Definition of Done and be independently reviewable.

### Epic A — v0.1.0 Release Gate Completion (Blocking)

**Goal:** Complete all v0.1.0 release gates G0–G7 so the v0.1.0 tag can be cut.

**Dependency:** Must complete before any v0.1.1+ work.

#### Story A1 — CI Qualification on Exact Head
All CI jobs must pass on the current `main` head. Blocked locally (no Docker/Postgres); runs on GitHub-hosted CI.

| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A1.1 | Run `arima-core-qualification.yml` on current `main` head | Workflow completes `success` on exact-head SHA; no skipped/startup-failed jobs | None | 1 day (CI only) |
| A1.2 | Run `secret-scan.yml` full-history gitleaks | No unallowlisted findings; detection of known secret shapes still fires | None | 0.5 day |
| A1.3 | Run the core qualification Redis step and `redis-qualification.yml` | Redis cache/Streams qualification and Compose container lifecycle pass | None | 0.5 day |
| A1.4 | Run `check-openapi-coverage.sh` + `validate-openapi.py` | Every `implemented` operation has a registered Rust route; contract-only operations excluded | None | 0.5 day |
| A1.5 | Verify `arima-core-qualification.yml` DB-backed tests actually run (not skip) | `ARIMA_REQUIRE_DB_TESTS=1` enforced; no skipped DB tests counted as pass | A1.1 | 0.5 day |

#### Story A2 — Database & Security Validation
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A2.1 | Independent security review of current implementation head | Review report with findings by severity; all P0/P1 resolved or accepted | A1.1 | 3 days |
| A2.2 | Independent domain review (accounting/inventory) | Domain sign-off on financial/inventory invariants | A1.1 | 3 days |
| A2.3 | Verify RLS audit: run `rls-audit.sql` against disposable PostgreSQL | `scripts/qualification/rls-audit.sql` passes; all tenant-owned tables have forced RLS + tenant-predicated `USING`/`WITH CHECK` policies (exact table count verified at runtime, not hard-coded) | None | 0.5 day |
| A2.4 | Verify runtime/worker/AI roles are non-superuser, NOBYPASSRLS, non-owner | Role attributes verified against bootstrap contract | None | 0.5 day |

#### Story A3 — Procurement & Inventory Gap Closure
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A3.1 | Add `quantity_on_hand` guard on stock issue path to prevent overselling | **DONE** — `rust-api/src/inventory.rs::movement()` now checks `quantity_on_hand >= requested` with `FOR UPDATE` before inserting ISSUE movements; DB trigger remains final defense; code compiles and passes clippy/fmt; concurrency test not yet executed locally (blocked by missing DB env) | None | 2 days |
| A3.2 | Implement inventory valuation policy + account mapping decision | Documented policy; account mapping configured in code or config | Business decision required | 2 days |
| A3.3 | Verify movement-ledger-to-balance reconciliation | `GET /inventory/stock/reconciliation` reports `RECONCILED` for test fixtures; drift detection works | None | 1 day |
| A3.4 | UOM conversion validation | Invalid/ambiguous UOM conversions rejected; documented UOM policy | None | 1 day |

#### Story A4 — POS & Finance Gap Closure
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A4.1 | Implement non-cash tender cancellation/expiry/retry transition | DRAFT non-cash tenders have auditable cancellation path; fail-closed session close | Business decision (deferred 2026-12-07) | 3 days |
| A4.2 | Implement signed, replay-protected, idempotent provider webhook processing | Webhook endpoint verifies HMAC signature, timestamp, event ID; idempotent handling | Business decision required | 3 days |
| A4.3 | Implement refund/reversal flows | Refund/reversal is auditable, immutable, tenant-scoped | A4.2 | 2 days |
| A4.4 | Cash/tender reconciliation per session | Expected vs counted totals compared per session; variance calculated and recorded (no formal variance approval workflow exists yet) | None | 2 day |
| A4.5 | Subledger-to-GL reconciliation | Postings reconcile to GL; balanced journals enforced | A4.4 | 2 days |

#### Story A5 — Integration & Recovery Qualification
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A5.1 | Qualify outbox worker image builds, read-only container smoke, security scans | Docker images build, run as UID 10001, Trivy scan clean | Docker/Postgres available | 1 day |
| A5.2 | Qualify worker ACL/recovery tests | Dead-letter requeue, lease expiry, fencing tested against disposable Postgres | Docker/Postgres available | 1 day |
| A5.3 | Stage receiver-side idempotency + webhook signature validation | Staging environment with real receiver; dedupe on `X-Arima-Event-Id` | Staging provisioned (phase 7) | 3 days |
| A5.4 | Add operational alert thresholds + incident runbooks | Alert thresholds defined; runbook created for dead-letter requeue (requeue script exists: `scripts/operations/requeue-outbox-dead-letter.sh`) | Observability owner | 2 days |

#### Story A6 — Staging & Release Qualification
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| A6.1 | Run end-to-end workflows across all business domains | Procure→receive→stock→sell→ship→invoice→pay→close flows pass on staging | Staging provisioned | 5 days |
| A6.2 | Establish telemetry + audit review + security tests | `/metrics` consumed; security tests pass; audit review completed | Staging provisioned | 3 days |
| A6.2b | Establish load baselines | Load/soak test results recorded (p50/p95/p99; 1000+ concurrent users target) | Staging provisioned | 3 days |
| A6.3 | Rehearse backup/restore, migration rollback, worker recovery, app rollback | Restore drill completed; rollback path verified | Backup destination owner-supplied | 3 days |
| A6.4 | Obtain independent security, domain, accounting approval | Sign-off recorded against exact artifact | A2.1, A2.2 | 2 days |
| A6.5 | Approve production cutover; retain rollback path | Cutover decision recorded; Python fallback retained until accepted | Owner decision | 1 day |

---

### Epic B — Deferred Module Implementation (v0.1.1+)

**Goal:** Implement modules explicitly deferred beyond v0.1.0. Each requires a separate ADR before implementation.

**Dependency:** Epic A complete + ADR approval per module.

#### Story B1 — Fixed Assets Module (Finance 1.1)
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| B1.1 | ADR for Fixed Assets module scope, boundaries, lifecycle | ADR accepted; module boundaries defined | Epic A | 1 day |
| B1.2 | Asset registration: create asset, assign category, purchase date, cost | `POST /api/v1/fixed-assets/assets`; tenant-scoped; idempotent; audited | B1.1 | 3 days |
| B1.3 | Depreciation calculation: straight-line, declining balance; schedule generation | Depreciation schedule computed; posted to GL as journal entries | B1.2 | 4 days |
| B1.4 | Disposal tracking: dispose asset, calculate gain/loss, post to GL | Disposal is atomic with journal posting; audit trail immutable | B1.3 | 3 days |

#### Story B2 — HCM Module (1.2)
**Note:** Explicitly deferred beyond v0.1.0 per `ERP-IMPLEMENTATION-ROADMAP.md`. Requires separate ADR.

| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| B2.1 | ADR for HCM module scope | ADR accepted; payroll/attendance/recruitment boundaries defined | Epic A | 1 day |
| B2.2 | Employee directory: centralized records, org hierarchy | `POST/GET /api/v1/hcm/employees`; org hierarchy queries; tenant-scoped | B2.1 | 3 days |
| B2.3 | Payroll processing: salary calculation, tax withholding, benefits | Payroll run produces balanced journal entries; tax calculations deterministic | B2.2 | 5 days |
| B2.4 | Time & attendance: timesheets, leave tracking, overtime | Timesheet submission/approval; leave balance tracking | B2.2 | 4 days |
| B2.5 | Performance management: goals, reviews, competencies | Review cycles; competency tracking; goal linkage | B2.2 | 4 days |
| B2.6 | Recruitment: job postings, applicant tracking, onboarding | Job postings; applicant pipeline; onboarding checklist | B2.2 | 4 days |
| B2.7 | Training & development: courses, skills, certifications | Course catalog; skill tracking; certification records with expiry | B2.2 | 3 days |

#### Story B3 — Manufacturing/MRP Module (1.4)
**Note:** Explicitly deferred beyond v0.1.0 per `ERP-IMPLEMENTATION-ROADMAP.md`. Requires separate ADR.

| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| B3.1 | ADR for MRP module scope | ADR accepted; BOM/routing/work-order boundaries defined | Epic A | 1 day |
| B3.2 | Multi-level BOMs + routing definitions | BOM tree with cost roll-up; routing with work centers | B3.1 | 4 days |
| B3.3 | Production planning: MPS, capacity planning, MRP | Material requirements calculated; capacity checked | B3.2 | 5 days |
| B3.4 | Work orders: production orders, shop floor control, quality inspections | Work order lifecycle; quality inspection recording | B3.3 | 5 days |
| B3.5 | Quality control: standards, inspection plans, non-conformance | Non-conformance tracking; disposition workflow | B3.4 | 3 days |
| B3.6 | Costing: standard/actual costing, variance analysis | Cost roll-up; variance reported against standard | B3.2 | 4 days |
| B3.7 | Maintenance: preventive maintenance, work orders, asset downtime | Maintenance schedule; downtime tracking | B1.2 (fixed assets) | 3 days |

#### Story B4 — SCM Gap Closure (1.3)
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| B4.1 | Logistics: shipment tracking, carrier management, delivery scheduling | Carrier master; tracking numbers; delivery schedule; ETA updates | None | 4 days |
| B4.2 | Warehouse put-away/picking/packing workflow | Directed put-away suggestions; pick lists; pack slips; shipping confirmation | None | 5 days |
| B4.3 | Demand planning: forecasting, safety stock calculation, reorder points | Forecast engine; safety stock auto-calculated; reorder alerts | None | 5 days |
| B4.4 | Logistics integration with procurement/receiving | Inbound shipment tied to PO; receiving matches shipment | None | 3 days |

#### Story B5 — CRM Gap Closure (1.5)
| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| B5.1 | Marketing campaigns: planning, execution tracking, ROI analysis | Campaign master; execution logs; ROI computed from linked orders | None | 4 days |
| B5.2 | Customer service: case management, SLA tracking, knowledge base | Case lifecycle; SLA breaches escalated; KB articles searchable | None | 5 days |
| B5.3 | Quotes & proposals: generation, approval workflows, conversion | Quote → order conversion; approval chain; version tracking | None | 4 days |
| B5.4 | Analytics: segmentation, churn analysis, lifetime value | Customer segments; churn probability; CLV calculation | None | 5 days |
| B5.5 | Sales pipeline: lead management, opportunity tracking, forecasting | Lead→opportunity→order pipeline; forecast by stage | None | 4 days |

---

### Epic C — Non-Functional Requirements Hardening (v0.1.1+)

**Goal:** Bring non-functional compliance to documented targets.

| Task ID | Task | Acceptance Criteria | Dependencies | Estimate |
|---|---|---|---|---|
| C1.1 | Establish API response SLO baseline (<200ms) | Load test results; p95 < 200ms for standard operations | Staging provisioned | 2 days |
| C1.2 | Load test: 1000+ concurrent users | Test report; system stable under load | Staging provisioned | 3 days |
| C1.3 | Document horizontal scaling limits of modular monolith | Scaling limits documented; decision point for service extraction | C1.2 | 1 day |
| C1.4 | Formal indexing strategy document | Indexes on all tenant-scanned query patterns; EXPLAIN ANALYZE reviewed | None | 1 day |
| C2.1 | TLS 1.3 + AES-256 at rest specification | Encryption standard documented; applied to staging | None | 1 day |
| C2.2 | GDPR/SOC2/ISO27001 control evidence mapping | Each control mapped to implemented evidence; gaps recorded | Security review (A2.1) | 3 days |
| C3.1 | Establish 99.9% uptime SLA + monitoring | SLO defined; alert destination configured; on-call runbook | Observability owner | 2 days |
| C3.2 | Live backup + restore drill (RPO < 1h, RTO < 4h) | Restore completed within RTO; data loss within RPO | Backup destination owner-supplied | 3 days |
| C3.3 | Automatic failover for critical services | Failover tested; no data loss on failover | Staging provisioned | 3 days |
| C4.1 | Test coverage gate (>80%) enforced in CI | Coverage threshold configured; builds fail below threshold | None | 1 day |
| C4.2 | Deployment guides + user manuals complete | All runbooks current; user guide covers all implemented workflows | Epic A complete | 2 days |
| C4.3 | Real-time metrics consumed by alerting system | `/metrics` scraped; alerts fire on saturation/error conditions | C3.1 | 1 day |

---

### Epic D — Architecture Decisions (prerequisites for deferred work)

| Task ID | Task | Decision Required | Dependencies | Estimate |
|---|---|---|---|---|
| D1.1 | Message broker decision: PostgreSQL outbox vs. RabbitMQ | ADR: keep outbox (current) or adopt RabbitMQ | None | 1 day |
| D1.2 | Microservices extraction decision | ADR: stay modular monolith or extract services | D1.1 | 1 day |
| D1.3 | OpenTelemetry tracing decision | ADR: adopt or defer | None | 0.5 day |
| D1.4 | AES-256 at rest pinning decision | ADR: specific encryption standard | None | 0.5 day |

---

## 3. Sprint/Phase Plan

### Phase 1 — v0.1.0 Release Gate Completion (Epic A)
**Duration:** 4–6 weeks (elapsed; gated on CI/staging availability)
**Owner:** Engineering lead + independent reviewers

| Week | Focus | Deliverable |
|---|---|---|
| 1 | CI qualification on exact head (A1) | All CI jobs green on `main` head |
| 2 | Security & domain review (A2) | Review reports; P0/P1 resolved |
| 3 | Procurement/inventory gaps (A3) | Overselling guard; reconciliation; UOM policy |
| 4 | POS/finance gaps (A4) | Webhook processing; reconciliation; variance approval |
| 5 | Integration & recovery (A5) | Worker qualification; alerts; runbooks |
| 6 | Staging & release (A6) | E2E tests; backup drill; approvals; v0.1.0 tag |

**Exit criteria:** All gates G0–G7 pass; v0.1.0 tag cut; release evidence recorded.

### Phase 2 — Architecture Decisions (Epic D)
**Duration:** 1 week
**Owner:** Architecture owner

**Deliverable:** Accepted ADRs for broker, microservices, tracing, encryption.

### Phase 3 — Deferred Modules (Epic B)
**Duration:** 12–16 weeks (parallel workstreams possible)
**Owner:** Domain leads per module

| Workstream | Module | Estimate |
|---|---|---|
| WS1 | Fixed Assets | 1 week |
| WS2 | SCM gaps (logistics, warehouse, demand planning) | 3 weeks |
| WS3 | CRM gaps (marketing, service, quotes, analytics) | 3 weeks |
| WS4 | HCM | 4 weeks |
| WS5 | MRP | 4 weeks |

**Dependency:** WS1 (fixed assets) must complete before B3.7 (maintenance asset downtime). All require Epic A + ADR approval.

### Phase 4 — Non-Functional Hardening (Epic C)
**Duration:** 4–6 weeks
**Owner:** DevOps/SRE + engineering

**Deliverable:** SLOs, alerts, coverage gate, backup drill, load test results.

---

## 4. Dependency Map

```
Epic D (ADRs) ──→ Epic B (deferred modules)
     ↑              ↑
Epic A (v0.1.0 gates) ──→ Epic C (NFR hardening)
     ↑
Staging provisioning (phase 7, owner-gated)
CI/Postgres availability (infrastructure)
```

### Critical principle — CI qualification is the gate

Per `ERP-IMPLEMENTATION-ROADMAP.md` line 1: **"current readiness is determined only by exact-head CI and the gates below, not by old branch/run links or retired plan snapshots."** No phase (A–D) is considered complete solely because code exists. Every phase requires exact-head CI qualification (`arima-core-qualification.yml`) to pass on the current `main` head. Coverage percentages (~70% Finance, ~60% SCM) reflect source presence only, not release readiness.

### Key implementation references

| Reference | Path | Relevance to plan |
|---|---|---|
| Migration head | `migrations/versions/0038_erp_crm_mfg_ext.py` | Current Alembic head; DoD requires tested downgrade or documented forward-recovery for any new migration |
| Outbox delivery signing | `rust-api/src/bin/outbox-worker.rs` | HS256 `X-Arima-Delivery-Token` signing; part of Epic A delivery qualification |
| UOM conversion routes | `rust-api/src/org_inventory_setup.rs` | Defines `/organization/branches`, `/inventory/uom`, `/inventory/uom/conversions` — supports Story A3.4 (UOM validation) |
| Local dev entry point | `scripts/arima-rust.sh` | `up`, `build`, `check`, `start`, `down` commands; local equivalent of CI checks |
| Accounts route | `api/openapi.yaml` + `rust-api/src/finance.rs` | `GET`/`POST /api/v1/accounts` implemented in Rust (cursor-paginated list; derived `normal_balance`) |
| Skip-to-fail enforcement | `scripts/qualification/verify-pytest-results.py --forbid-skipped` | CI line 534 prevents skipped DB tests from counting as pass |
| RLS audit script | `scripts/qualification/rls-audit.sql` | Runs at CI line 419; verifies forced RLS + tenant-predicated policies (table count verified at runtime) |

**Critical path:**
1. CI/Postgres availability → A1 (CI qualification)
2. A1 → A2 (security/domain review)
3. A2 → A6.4 (independent approval)
4. Staging provisioning → A5.3, A6.1, A6.2, C1.1, C1.2, C3.3
5. Epic A complete → Epic B start
6. Epic D (ADRs) → Epic B start (per module)

**Blockers (owner-gated):**
- Staging provisioning: KUBE_CONFIG_STAGING, STAGING_KUBE_CONTEXT, staging PostgreSQL, staging OIDC issuer, NetworkPolicy exceptions
- Backup storage + restore: default StorageClass for the `arima-db-backup` PVC, `arima-api-secrets`, and a live restore drill for `k8s/staging/backup-cronjob.yaml`
- v0.1.0 tag push: blocked server-side (GH013, GitHub Support ticket only path)

---

## 5. Risk Register

| Risk | Impact | Likelihood | Mitigation | Owner |
|---|---|---|---|---|
| No local Docker/Postgres — cannot run DB-backed tests | High | High | Use GitHub Actions CI; qualify on exact head via workflow | Engineering |
| Staging provisioning blocked (owner inputs) | High | High | Escalate to owner; document inputs needed | Product owner |
| v0.1.0 tag push blocked server-side (GH013) | Medium | Medium | GitHub Support ticket path; document in release notes | Release owner |
| Business decision delays (UOM policy, non-cash tenders, GL integration) | Medium | Medium | Time-box decisions; document as assumptions | Product owner |
| HCM/MRP scope creep before v0.1.0 complete | High | Medium | Enforce ADR gate; defer explicitly | Architecture owner |
| Overselling/negative stock not prevented | High | Medium | **Mitigated** — `quantity_on_hand` guard added to stock issue path (A3.1, commit `8bc7f40`); DB trigger remains final defense | Engineering |

---

## 6. Definition of Done (per task)

A task is complete only when:
1. Source code implemented and committed
2. Unit tests pass (pure rules)
3. PostgreSQL integration tests pass (persistence, RLS, transactions)
4. API contract tests pass (externally visible behavior)
5. Negative permission, cross-tenant, duplicate/idempotency, concurrency tests included
6. OpenAPI contract updated (`api/openapi.yaml`) and `check-openapi-coverage.sh` passes
7. Migration added (single parent, tested downgrade or documented forward-recovery)
8. Docs updated (`AGENTS.md`, roadmap, runbooks as applicable)
9. `/arima-review` run; findings addressed
10. CI passes on exact head (where DB available)

---

## 7. Success Metrics

| Metric | Target | Current | Measurement |
|---|---|---|---|
| v0.1.0 release gates passed | 7/7 | 0/7 (blocked on CI) | `.ship/state.yml`, CI runs |
| Test coverage | >80% | Not measured | Coverage report in CI |
| API response p95 | <200ms | Not measured | Load test results |
| Concurrent users | 1000+ | Not tested | Load test results |
| Backup RPO/RTO | <1h / <4h | Not tested | Restore drill evidence |
| Critical/security findings | 0 open | Unknown | Security review (A2.1) |

---

## 8. Immediate Next Steps (Next 2 Weeks)

| Priority | Action | Owner | Due |
|---|---|---|---|
| P0 | Push all local commits to `main` (5 commits ahead) | Release owner | Immediate |
| P0 | Trigger `arima-core-qualification.yml` on `main` via GitHub Actions | Engineering | Week 1 |
| P0 | Run `check-openapi-coverage.sh` + `validate-openapi.py` locally | Engineering | Week 1 |
| P1 | Escalate staging provisioning inputs to owner (KUBE_CONFIG_STAGING, etc.) | Product owner | Week 1 |
| P1 | Schedule independent security + domain reviews | Product owner | Week 2 |
| P2 | Draft ADRs for deferred modules (HCM, MRP, Fixed Assets) | Architecture owner | Week 2 |

---

**Related documents:**
- `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` — phase checklist and exit gates
- `docs/software/operations/delivery-pipeline.md` — end-to-end delivery procedure
- `docs/software/operations/KUBERNETES-STAGING-PLAN.md` — staging deploy target
- `docs/software/operations/production-runbook.md` — production readiness checklist
- `docs/agents/CODING-STANDARDS.md` — coding standards (loaded into OpenCode via `opencode.json`)
- `docs/agents/ENGINEERING-PLAYBOOK.md` — lifecycle and review rules
- `.ship/state.yml` — ship pipeline state (phase 7 current; gate fields owned by gate script)

# ERP Requirements Traceability Scheme

**Applies to:** `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` (multi-tenant ERP, Rust/Axum modular monolith, PostgreSQL)  
**Proposed process location:** `docs/process/REQUIREMENTS-TRACEABILITY.md`  
**Baseline:** Draft `ERP-REQ-v1.1`; no approved release tag exists yet.

---

## 1. Requirement ID Convention

### 1.1 Format

| Kind | Pattern | Example |
|---|---|---|
| Functional capability requirement | `ERP-<DOMAIN>-<CAP>-<NNN>` | `ERP-FIN-GL-001` |
| Cross-domain requirement | `ERP-XD-<NNN>` | `ERP-XD-001` |
| Non-functional requirement | `ERP-NFR-<NNN>` | `ERP-NFR-001` |
| Non-goal | `ERP-NG-<NNN>` | `ERP-NG-001` |
| Acceptance criterion (not a requirement) | `<REQ-ID>.AC<n>` | `ERP-FIN-GL-001.AC2` |
| Test case | `TC-<DOMAIN>-<CAP>-<NNN>-<nn>` | `TC-FIN-GL-001-01` |
| Evidence record | `EV-<DOMAIN>-<CAP>-<NNN>-<nn>` | `EV-FIN-GL-001-01` |
| Change request | `CR-<YYYY>-<NNN>` | `CR-2026-001` |

**Rules**

1. Uppercase ASCII, hyphen-separated, 3-digit zero-padded numbers (`001`–`999`).
2. IDs are immutable and never reused, including after withdrawal or supersession.
3. IDs are opaque: if a requirement is recategorised, keep its ID and update attributes; never renumber.
4. One requirement ID = one testable requirement. A capability row gets `...-001`; derived/child requirements take `002`, `003`, … sequentially under the same prefix.
5. Acceptance criteria are qualified suffixes of the parent requirement, not standalone IDs.
6. A test may verify several requirements: its ID carries the primary requirement, and additional links are recorded in the trace matrix.
7. Do not encode priority, release, team, or fiscal year in IDs; those are metadata that change.

### 1.2 Prefix Registry

| Domain / category | Domain code | Capability codes |
|---|---|---|
| 1.1 Finance & Accounting | `FIN` | `GL`, `AP`, `AR`, `CM`, `FA`, `BUD` |
| 1.2 Human Capital Management | `HCM` | `EMP`, `PAY`, `TNA`, `PERF`, `REC`, `LRN` |
| 1.3 Supply Chain Management | `SCM` | `INV`, `PROC`, `ORD`, `LOG`, `WH`, `DEM` |
| 1.4 Manufacturing / MRP | `MFG` | `BOM`, `PP`, `WO`, `QA`, `CST`, `MNT` |
| 1.5 Customer Relationship Management | `CRM` | `CON`, `PIPE`, `CAMP`, `CS`, `QUO`, `ANLT` |
| 2. Cross-domain | `XD` | category-only: `ERP-XD-NNN` |
| 3. Non-functional | `NFR` | category-only: `ERP-NFR-NNN` |
| 4. Non-goals | `NG` | category-only: `ERP-NG-NNN` |

### 1.3 Numeric Scheme

- `001` in each functional prefix is reserved for the baseline capability-level requirement.
- `002`–`899`: derived requirements added under that capability, at draft intake and validated before baseline approval.
- `900`–`999`: reserved for temporary/decision-pending requirements; they must be resolved, promoted to a normal number via CR, or withdrawn before release.
- `XD`, `NFR`, `NG`: sequential from `001`, following document order at baseline. Do not pre-reserve blocks by topic.
- Numbers are never reused or renumbered; withdrawn IDs remain in the register with terminal status.
- Cross-prefix consistency is enforced by CI (format regex, uniqueness, registry membership).

**Decision identifiers:** use the canonical unpadded form `D1`–`D12` in the blocking-decisions register and all links. Do not use `D01`, `D-01` or other aliases; IDs are stable references, not requirement IDs.

### 1.4 Baseline ID Register

**Functional capability rows (30)**

| Domain | Capability | ID |
|---|---|---|
| Finance & Accounting | General Ledger | `ERP-FIN-GL-001` |
| Finance & Accounting | Accounts Payable | `ERP-FIN-AP-001` |
| Finance & Accounting | Accounts Receivable | `ERP-FIN-AR-001` |
| Finance & Accounting | Cash Management | `ERP-FIN-CM-001` |
| Finance & Accounting | Fixed Assets | `ERP-FIN-FA-001` |
| Finance & Accounting | Budgeting | `ERP-FIN-BUD-001` |
| Human Capital Management | Employee Directory | `ERP-HCM-EMP-001` |
| Human Capital Management | Payroll | `ERP-HCM-PAY-001` |
| Human Capital Management | Time & Attendance | `ERP-HCM-TNA-001` |
| Human Capital Management | Performance | `ERP-HCM-PERF-001` |
| Human Capital Management | Recruitment | `ERP-HCM-REC-001` |
| Human Capital Management | Learning | `ERP-HCM-LRN-001` |
| Supply Chain Management | Inventory | `ERP-SCM-INV-001` |
| Supply Chain Management | Procurement | `ERP-SCM-PROC-001` |
| Supply Chain Management | Order Management | `ERP-SCM-ORD-001` |
| Supply Chain Management | Logistics | `ERP-SCM-LOG-001` |
| Supply Chain Management | Warehouse | `ERP-SCM-WH-001` |
| Supply Chain Management | Demand Planning | `ERP-SCM-DEM-001` |
| Manufacturing / MRP | BOM and Routings | `ERP-MFG-BOM-001` |
| Manufacturing / MRP | Production Planning | `ERP-MFG-PP-001` |
| Manufacturing / MRP | Work Orders | `ERP-MFG-WO-001` |
| Manufacturing / MRP | Quality | `ERP-MFG-QA-001` |
| Manufacturing / MRP | Costing | `ERP-MFG-CST-001` |
| Manufacturing / MRP | Maintenance | `ERP-MFG-MNT-001` |
| Customer Relationship Management | Contacts | `ERP-CRM-CON-001` |
| Customer Relationship Management | Sales Pipeline | `ERP-CRM-PIPE-001` |
| Customer Relationship Management | Campaigns | `ERP-CRM-CAMP-001` |
| Customer Relationship Management | Customer Service | `ERP-CRM-CS-001` |
| Customer Relationship Management | Quotes | `ERP-CRM-QUO-001` |
| Customer Relationship Management | Analytics | `ERP-CRM-ANLT-001` |

**Cross-domain rows (Section 2)**

| ID | Requirement |
|---|---|
| `ERP-XD-001` | Tenant isolation |
| `ERP-XD-002` | RBAC and segregation of duties |
| `ERP-XD-003` | Audit events |
| `ERP-XD-004` | Approval policies |
| `ERP-XD-005` | Idempotency |
| `ERP-XD-006` | Localization |
| `ERP-XD-007` | Privacy |

**Non-functional rows (Section 3)**

| ID | Area |
|---|---|
| `ERP-NFR-001` | API latency |
| `ERP-NFR-002` | Concurrency |
| `ERP-NFR-003` | Horizontal scale |
| `ERP-NFR-004` | Database |
| `ERP-NFR-005` | Transport |
| `ERP-NFR-006` | At rest |
| `ERP-NFR-007` | Authentication |
| `ERP-NFR-008` | Authorization |
| `ERP-NFR-009` | Audit |
| `ERP-NFR-010` | Compliance |

**Non-goal rows (Section 4, not requirements)**

| ID | Non-goal |
|---|---|
| `ERP-NG-001` | No microservice split or distributed transaction coordinator |
| `ERP-NG-002` | No local password or refresh-token implementation duplicating the OIDC provider |
| `ERP-NG-003` | No production migration, deployment, secret change, or live infrastructure mutation through this scope document |
| `ERP-NG-004` | No selection of inventory costing, payroll tax jurisdiction, depreciation method, or legal retention schedule without business and jurisdictional decisions |
| `ERP-NG-005` | No GDPR/SOC 2/ISO certification claim from code changes alone |

`ERP-NG-*` records are constraints on scope. They do not receive acceptance tests. A proposal that contradicts one requires a CR and explicit approval; if approved, create a new `ERP-<DOMAIN>-...` requirement rather than editing the non-goal.

**Extended v1.1 rows (applied in the baseline revision)**

| ID | Requirement |
|---|---|
| `ERP-XD-008` | RLS enforcement per ADR-009 |
| `ERP-XD-009` | Organization and legal entity (multi-company, intercompany, consolidation) |
| `ERP-XD-010` | Shared reference data (UoM, FX, tax, numbering) |
| `ERP-XD-011` | Fiscal period and close management |
| `ERP-XD-012` | Transactional outbox and consistency |
| `ERP-XD-013` | API contract (versioning, pagination, rate limits, errors) |
| `ERP-XD-014` | Observability |
| `ERP-XD-015` | Security operations |

| ID | Area |
|---|---|
| `ERP-NFR-011` | Availability / SLO |
| `ERP-NFR-012` | Recovery and backup (RTO/RPO, PITR) |
| `ERP-NFR-013` | Reference sizing / data volume |

These IDs are applied to the §1–§3 tables in `ERP-DOMAIN-REQUIREMENTS.md` as of v1.1. Section 5
(shared platform domains) rows still require individual ID allocation via CR (suggested new
capability prefixes such as `ERP-XD-LE-...`, `ERP-XD-FX-...`, `ERP-XD-PER-...`, `ERP-XD-REF-...`,
`ERP-XD-WFL-...`, `ERP-XD-OUT-...`, `ERP-XD-OBS-...`, `ERP-XD-SEC-...`, `ERP-XD-RPT-...`).

---

## 2. Requirement Metadata

### 2.1 Required Attributes

| Attribute | Field | Rule / example |
|---|---|---|
| ID | `requirement_id` | Immutable primary key; `ERP-FIN-GL-001` |
| Title | `title` | Short capability name; `General Ledger` |
| Requirement statement | `statement` | Normalised shall statement from "Required behavior" |
| Key controls | `controls` | Exact controls from source row; each should be testable |
| Acceptance criteria | `ac[]` | One or more verifiable criteria; IDs `ERP-FIN-GL-001.AC1`… |
| Source | `source_doc`, `source_section`, `source_commit` | File path, heading, Git SHA of baseline |
| Owner | `owner_role` | Accountable role, not a person: `Finance Domain Lead` |
| Priority | `priority` | `Must` / `Should` / `Could`; baseline rows are `Must` unless changed by CR |
| Verification method | `method`, `method_detail` | One of `Test`, `Demonstration`, `Inspection`, `Analysis`, plus qualifier; NFRs must state metric and measurement recipe |
| Lifecycle status | `status` | `Draft` → `Approved` → `Planned` → `InBuild` → `Implemented` → `Verified`; terminal: `Withdrawn`, `Superseded`, `Deferred` |
| Version | `version` | `MAJOR.MINOR`; starts `1.1` when this Draft v1.1 baseline is approved |
| Linked items | `links[]` | Roadmap items, ADRs/design docs, tests, evidence, CRs, dependencies |
| Effective baseline | `baseline` | `ERP-REQ-v1.1` |

**Verification method definitions**

- **Test** — executable automated or scripted manual check with pass/fail result against AC.
- **Demonstration** — observed operation of the working system against a scripted scenario.
- **Inspection** — review of code, schema, configuration, policy, or deployment evidence.
- **Analysis** — measurement or calculation against a quantitative target (load test, `EXPLAIN (ANALYZE, BUFFERS)`, scan, reconciliation proof).

### 2.2 Where Metadata Lives

| Data | System of record | Location |
|---|---|---|
| Requirement text, controls, AC, owner, priority, method, source, version history | Git | `docs/requirements/register/requirements.csv` (or one YAML file per requirement); human view in `ERP-DOMAIN-REQUIREMENTS.md` |
| Lifecycle status, roadmap/design/test/evidence/CR links | PostgreSQL | `req` schema (append-only history tables) |
| Test definitions and mappings | Git (tests) + PostgreSQL index | `docs/requirements/test-map.csv`; CI publishes to `req.test_case` |
| Evidence artifacts | Immutable object storage; metadata in PostgreSQL | `req.evidence`; artifact URI + SHA-256 |
| Generated coverage/status reports | Derived only | `docs/requirements/status.generated.md` |

**PostgreSQL tables (minimum)**

| Table | Key columns |
|---|---|
| `req.requirement` | `requirement_id` PK, `title`, `domain`, `capability`, `owner_role`, `priority`, `method`, `current_version`, `status`, `baseline` |
| `req.requirement_version` | `requirement_id`, `version` (PK together), `statement`, `controls`, `acceptance_criteria`, `change_reason`, `approved_by`, `approved_at`, `git_commit` |
| `req.requirement_link` | `requirement_id`, `target_type` (`roadmap`, `design`, `test`, `evidence`, `cr`, `dependency`), `target_id`, `relation`, `created_at` |
| `req.test_case` | `test_id` PK, `title`, `type`, `method`, `location`, `owner`, `status` |
| `req.test_requirement` | `test_id`, `requirement_id`, `ac_id`, `is_primary` |
| `req.evidence` | `evidence_id` PK, `test_id`, `requirement_id`, `artifact_uri`, `sha256`, `environment`, `commit_sha`, `result`, `executed_at`, `verifier`, `status` (`valid`/`stale`) |
| `req.change_request` | `cr_id` PK, `requirement_id`, `from_version`, `to_version`, `rationale`, `impact`, `status`, `approver`, `approved_at` |

**Sync rules**

- Git is authoritative for specification fields. A merge to the requirements register triggers validation and imports a new `requirement_version` row.
- PostgreSQL is authoritative for execution state and links. Status is never hand-edited in the register; export snapshots as generated files.
- No bidirectional editing: spec changes go through Git + CR; status/evidence changes go through the application or admin API with audit.
- CI must reject duplicate/invalid IDs, missing AC for `Must` rows, NFRs without numeric thresholds, and orphan test/evidence links.

---

## 3. Traceability Workflow

### 3.1 Flow and Gates

| Step | Artifact | Required link | Gate |
|---|---|---|---|
| 1. Baseline | Draft requirements doc + ID register | Requirement ID on every row | Assign IDs while Draft; CI validates format/uniqueness and AC links before approval; create immutable baseline tag only after approval |
| 2. Roadmap | Roadmap item / epic / release | Roadmap item → one or more requirement IDs | Every `Must` requirement has ≥1 roadmap item before build; every roadmap item cites ≥1 ID |
| 3. Design | ADR, module design doc, API/event contract, migration plan | Design doc → requirement IDs; requirement → design link | Design covers all AC of the requirement; NFR design addresses metric and measurement method |
| 4. Build | Commits / PRs | PR description references IDs | No behaviour change without an ID; PR template requires ID |
| 5. Test | Test case in repo or manual script | Test ID `<->` requirement + AC | Every requirement has ≥1 test per AC; every `Must` AC has at least one positive and one negative/boundary test where applicable |
| 6. Evidence | CI report, load-test report, scan, signed approval | Evidence → test → requirement | Evidence records commit SHA, environment, dataset, result, verifier; artifact hash stored |
| 7. Acceptance | Verification sign-off | Verifier sets status `Verified` | Only valid, non-stale evidence for current requirement version counts |

**Coverage queries (examples)**

- Requirements with no roadmap item: `requirement_link` missing `roadmap`.
- Requirements with no test: missing `test` link where `status NOT IN ('Withdrawn','Superseded')`.
- Verified requirements with stale evidence: linked `evidence.status = 'stale'`.
- Tests referencing unknown requirements: orphan check at CI.

### 3.2 Acceptance-Test Mapping Template

Store as `docs/requirements/test-map.csv`; tests may also carry requirement tags so CI can cross-check.

```csv
test_id,requirement_id,ac_id,precondition,test_title,type,method,steps_or_ref,expected_result,environment,commit_sha,evidence_id,result,executed_at,verifier,defect_id
TC-FIN-GL-001-01,ERP-FIN-GL-001,AC1,Open period exists with chart of accounts,Reject unbalanced journal entry,automated,integration,tests/finance/gl_unbalanced.rs,HTTP 422; no journal persisted; audit event recorded,staging,<sha>,EV-FIN-GL-001-01,pass,2026-12-18,qa-lead,
TC-FIN-GL-001-02,ERP-FIN-GL-001,AC2,Period 2026-11 is closed,Reject posting to closed period,automated,integration,tests/finance/gl_closed_period.rs,HTTP 409; no journal persisted,staging,<sha>,EV-FIN-GL-001-02,pass,2026-12-18,qa-lead,
TC-NFR-001-01,ERP-NFR-001,AC1,Standard read/write operation set; load profile recorded,API p95 latency under 200 ms,automated,load,perf/load/api-latency.js,Report shows p95 ≤ 200 ms excluding external provider latency,staging,<sha>,EV-NFR-001-01,pass,2026-12-18,platform-lead,
```

| Column | Required | Notes |
|---|---|---|
| `test_id` | yes | Unique; embeds primary requirement |
| `requirement_id` | yes | Must exist in register |
| `ac_id` | yes | Must exist on that requirement version |
| `test_title` | yes | Behaviour being verified |
| `type` | yes | `automated` / `manual` |
| `method` | yes | `Test` / `Demonstration` / `Inspection` / `Analysis` |
| `steps_or_ref` | yes | File path + test name, or script reference |
| `expected_result` | yes | Directly derived from AC; measurable for NFRs |
| `environment` | yes | `local`, `ci`, `staging`, `prod-like` |
| `commit_sha` | yes | Version actually exercised |
| `evidence_id` | on execution | Links to immutable artifact |
| `result` | on execution | `pass` / `fail` / `blocked` / `not_run` |
| `executed_at`, `verifier` | on execution | UTC timestamp and verifier role/identity |
| `defect_id` | when failed | Tracker issue |

A single test verifying multiple requirements gets one primary row and extra `req.test_requirement` links in the database; the CSV may repeat `test_id` with a different `requirement_id`.

### 3.3 Change Control and Versioning

- **Baseline tags:** create immutable `ERP-REQ-v1.1` only after this Draft v1.1 is approved. Subsequent approved clarifications publish `v1.2`, `v1.3`, etc. (or `v2.0` for a scope-breaking change); never create a tag for an unapproved draft.
- **Requirement version:** `MAJOR.MINOR`. `MINOR` = clarification/wording with no change to behaviour, controls, or acceptance. `MAJOR` = any change to statement, controls, AC, priority, or scope.
- **Change request:** `CR-YYYY-NNN` records requirement ID, `from_version → to_version`, rationale, impact (roadmap, design, tests, evidence, release), approver, and date.
- **Approvers:** requirement owner + product owner; add Platform/Security Lead for `XD`/`NFR` and cross-tenant/security impact; add Compliance Lead for privacy, retention, compliance, or jurisdiction items. Non-goal changes require product owner + architecture owner.
- **New version, never overwrite:** approved versions are append-only rows in `req.requirement_version`. Draft edits before approval may be amended in place with an audit note.
- **Material scope growth:** create a new requirement ID (`002+`) instead of mutating an approved one when the change introduces a distinct behaviour; link `supersedes` / `superseded_by`.
- **Evidence invalidation:** on a `MAJOR` change, linked evidence for affected AC is marked `stale`; affected tests are flagged for update; status reverts to `Approved`/`InBuild` until re-verified. `MINOR` changes do not invalidate evidence unless they alter an AC.
- **Withdrawal:** set status `Withdrawn` or `Superseded`, record reason and replacement ID, retain all links and history; never delete rows or recycle IDs.
- **Urgent fixes:** may be implemented before documentation catches up only with a retroactive CR opened within the same release cycle; evidence cannot be marked valid until the CR is approved.

---

## 4. Worked Example

The examples below show proposed priority **Must** values for the Draft v1.1 baseline; no requirement is approved until the named-owner baseline approval is recorded. After approval, priority changes require a CR. Owners are accountable roles.

### 4.1 Finance & Accounting

| ID | Required behaviour | Key controls | Priority | Owner | Verification method | Acceptance criteria (summary) |
|---|---|---|---|---|---|---|
| `ERP-FIN-GL-001` | Chart of accounts, journal drafts/posting, trial balance, income statement, balance sheet | Debits equal credits; open-period/date checks; immutable posted journals; reversal workflow | Must | Finance Domain Lead | **Test** (automated integration + property tests for balance/immutability) + **Inspection** (schema constraints, triggers) | AC1 unbalanced journal rejected and nothing persisted; AC2 posting to closed period rejected; AC3 posted journal immutable, correction only via linked reversal; AC4 TB/IS/BS totals reconcile to posted journals |
| `ERP-FIN-AP-001` | Vendor master, invoice capture/validation, due dates, payment tracking | Duplicate invoice detection; approval limits; vendor/tenant scope | Must | Finance Domain Lead | **Test** (duplicate-detection negatives, approval-limit boundaries, cross-tenant access denial) + **Demonstration** (invoice-to-payment flow) | AC1 duplicate invoice blocked within tenant; AC2 payment above limit requires approval; AC3 vendor/invoice from another tenant not readable or usable |
| `ERP-FIN-AR-001` | Customer invoices, receipts/collections, aging | Allocation rules; credit notes; receivable subledger-to-GL reconciliation | Must | Finance Domain Lead | **Test** (allocation, credit note, aging, reconciliation equality) + **Inspection** (signed reconciliation report) | AC1 receipts allocate per configured rule; AC2 credit note reduces receivable and posts balanced GL entry; AC3 subledger control balance equals GL at period end |
| `ERP-FIN-CM-001` | Bank/cash accounts, statement import, reconciliation, cash forecast, liquidity view | Reconciliation audit; no silent balance adjustment | Must | Finance Domain Lead | **Test** (import, match, reconcile, adjustment requires approval and writes audit event) + **Inspection** (audit trail sample) | AC1 unmatched statement lines remain visible; AC2 any balance adjustment creates approval + audit record; AC3 forecast/liquidity view derives from reconciled and open items with documented horizon |
| `ERP-FIN-FA-001` | Asset register, capitalization, depreciation schedules, disposal | Depreciation policy and effective dates; disposal approval; GL integration | Must | Finance Domain Lead | **Test** (depreciation cases, effective-date boundaries, disposal approval, GL linking) + **Analysis** (policy configuration review against approved method) | AC1 schedule recalculates correctly from policy and effective date; AC2 disposal without approval denied; AC3 depreciation and disposal journals reconcile to GL |
| `ERP-FIN-BUD-001` | Versioned budgets, allocations, variance reporting, approvals | Segregation of duties; locked approved versions | Must | Finance Domain Lead | **Test** (SoD denial cases, immutability of locked version, variance arithmetic) + **Demonstration** (budget approval and variance report) | AC1 requester cannot approve own budget; AC2 locked approved version cannot be edited; AC3 variance equals actual minus budget per account/period |

### 4.2 Manufacturing / MRP

| ID | Required behaviour | Key controls | Priority | Owner | Verification method | Acceptance criteria (summary) |
|---|---|---|---|---|---|---|
| `ERP-MFG-BOM-001` | Multi-level BOMs, revisions, operations and work centers | Effective dates; cycle detection; revision control | Must | Manufacturing Domain Lead | **Test** (cycle rejection, effective-date resolution, revision immutability) + **Inspection** (revision/effective-date schema) | AC1 cyclic BOM rejected at save; AC2 BOM/revision selected correctly at a given effective date; AC3 released revision immutable; new revision required for change |
| `ERP-MFG-PP-001` | Master schedule, capacity and material requirements | Time-phased demand; lead times; finite/infinite capacity policy | Must | Manufacturing Domain Lead | **Test** (time-phased MRP cases, lead-time offsets, capacity-mode behaviour) + **Demonstration** (planning run to planned orders) | AC1 requirements are time-phased by due date; AC2 lead time offsets order release dates; AC3 capacity policy in force is explicit in outputs and no implicit finite/infinite assumption |
| `ERP-MFG-WO-001` | Release/execute/complete orders and shop-floor reporting | Material issue/return; labor/time capture; controlled transitions | Must | Manufacturing Domain Lead | **Test** (allowed/denied state transitions, material and labour postings) + **Demonstration** (release → report → complete) | AC1 only valid next states accepted; AC2 material issue/return and labor/time captured with actor and timestamp; AC3 completion blocked while open required operations remain |
| `ERP-MFG-QA-001` | Inspection plans, results, non-conformance, corrective actions | Lot/serial traceability; quarantine and release authority | Must | Manufacturing Domain Lead | **Test** (lot/serial trace query, quarantine blocks issue/use, unauthorized release denied) + **Inspection** (release-authority configuration) | AC1 affected lots traceable both directions; AC2 quarantined stock cannot be issued or consumed; AC3 only authorised role can release |
| `ERP-MFG-CST-001` | Standard/actual costs and variances | Approved cost method; reconciliation to GL; no implicit costing policy | Must | Manufacturing Domain Lead | **Test** (variance calculation, cost-to-GL reconciliation, missing-policy rejection) + **Analysis** (cost-method configuration review) | AC1 transactions fail clearly when no approved cost method exists; AC2 variances compute from configured method; AC3 inventory/WIP/COGS values reconcile to GL |
| `ERP-MFG-MNT-001` | Preventive schedules, maintenance work orders, downtime | Asset history; safety and downtime audit | Must | Manufacturing Domain Lead | **Test** (schedule generation, downtime capture, audit records) + **Demonstration** (preventive schedule to completed work order) + **Inspection** (safety checklist and audit sample) | AC1 preventive work orders generated per schedule and asset; AC2 downtime captures reason, start/end, asset; AC3 all changes appear in asset history and audit trail |

### 4.3 Non-Functional Requirements

| ID | Target (from Section 3) | Priority | Owner | Verification method | Acceptance evidence |
|---|---|---|---|---|---|
| `ERP-NFR-001` | API p95 ≤ 200 ms for defined standard read/write operations under representative load | Must | Platform Lead | **Analysis** (load test against AC1) | AC1 p95 ≤ 200 ms over the named operation list; report records dataset, hardware, pool size, concurrency, percentile method; external provider latency excluded |
| `ERP-NFR-002` | Sustain 100 req/s mixed (80% read / 20% write) and 200 concurrent authenticated sessions; zero lost updates and zero cross-tenant leakage | Must | Platform Lead | **Test** (parallel API + PostgreSQL tests using runtime role) + **Analysis** (load test with reference dataset, hardware, pool size and duration recorded) | AC1 sustain 100 req/s at the 80/20 mix and 200 concurrent authenticated sessions; AC2 zero lost updates; AC3 zero cross-tenant rows returned or written; include a hot-tenant/noisy-neighbor test; tests use the non-superuser runtime role |
| `ERP-NFR-003` | Stateless API replicas; independently scalable workers | Must | Platform Lead | **Test** (multi-replica staging run) + **Inspection** (deployment config, no sticky sessions/local session state) | AC1 requests succeed across replicas with no sticky session; AC2 retries remain idempotent; AC3 shared DB correctness holds under replica scale-out |
| `ERP-NFR-004` | Query plans, tenant-aware indexes, bounded pools, statement/lock timeouts | Must | DBA / Performance Lead | **Analysis** (`EXPLAIN (ANALYZE, BUFFERS)`, pool saturation and lock-contention reports) + **Inspection** (index and timeout configuration) | AC1 standard-operation plans show tenant-aware index use; AC2 pool size bounded and saturation measured; AC3 statement and lock timeouts configured and demonstrated |
| `ERP-NFR-005` | TLS 1.3 at public ingress and service-to-service boundaries where supported | Must | Platform Lead | **Inspection** (TLS configuration scan + deployment configuration review) | AC1 ingress scan shows TLS 1.3; AC2 internal boundary configuration documented; any unsupported boundary explicitly recorded with risk owner |
| `ERP-NFR-006` | AES-256-equivalent encryption at rest via managed database, volume and backup encryption | Must | Platform Lead | **Inspection** (provider configuration evidence + restore test) | AC1 database, volume, and backup encryption evidence attached; AC2 restore test succeeds; claim limited to implemented layers—no application-level encryption claim unless implemented |
| `ERP-NFR-007` | Short-lived signed JWT access tokens; refresh lifecycle owned by configured OIDC provider | Must | Security Lead | **Test** (JWKS, issuer, audience, expiry, key-rotation, revocation tests) | AC1 wrong issuer/audience/expired token rejected; AC2 key rotation handled without outage; AC3 revoked refresh/access path denied; AC4 no local refresh-token implementation (`ERP-NG-002`) |
| `ERP-NFR-008` | Tenant-scoped RBAC with explicit permission checks | Must | Security Lead | **Test** (negative tests: cross-tenant and insufficient-permission cases) | AC1 cross-tenant access denied and non-enumerable; AC2 missing permission denied on every mutating and sensitive read endpoint; AC3 results remain true when tested with runtime role |
| `ERP-NFR-009` | Append-only, tamper-resistant business audit trail | Must | Platform Lead | **Test** (database privilege/trigger tests, audit completeness assertions) + **Inspection** (privilege review) | AC1 application role cannot update/delete audit rows; AC2 create/update/delete and required read/export events captured with actor, tenant, action, entity, timestamp, request ID, safe metadata; AC3 blocking audit write blocks the business mutation (or documented durable fallback) |
| `ERP-NFR-010` | GDPR, SOC 2, ISO 27001 control alignment | Must | Compliance Lead | **Inspection** (control mapping, evidence, policies, independent assessment) + **Analysis** (gap analysis against target frameworks) | AC1 control mapping with evidence owners approved; AC2 gaps tracked with remediation owners; AC3 public claims state alignment only, never certification (`ERP-NG-005`) |

**Related requirement pairs:** `ERP-NFR-008` verifies implementation of `ERP-XD-002`; `ERP-NFR-009` verifies tamper-resistance and completeness of `ERP-XD-003`; `ERP-NFR-002` includes the concurrency dimension of `ERP-XD-001`. Keep both IDs: the `XD` row is the functional obligation; the `NFR` row is the measurable assurance target.

**Reminder:** NFR targets are requirements, not measured results. Record the baseline, measurement method, and percentile methodology before reporting conformance.

### 4.4 Sample Execution Records

| Test ID | Requirement / AC | Method | Commit | Evidence | Result |
|---|---|---|---|---|---|
| `TC-FIN-GL-001-01` | `ERP-FIN-GL-001.AC1` | Automated integration | `a1b2c3d` | `EV-FIN-GL-001-01` | pass |
| `TC-FIN-GL-001-03` | `ERP-FIN-GL-001.AC3` | Automated integration | `a1b2c3d` | `EV-FIN-GL-001-03` | pass |
| `TC-MFG-BOM-001-01` | `ERP-MFG-BOM-001.AC1` | Automated integration | `a1b2c3d` | `EV-MFG-BOM-001-01` | pass |
| `TC-MFG-CST-001-03` | `ERP-MFG-CST-001.AC3` | Automated integration + reconciliation | `a1b2c3d` | `EV-MFG-CST-001-03` | fail → defect `ERP-142` |
| `TC-NFR-002-01` | `ERP-NFR-002.AC1` | Parallel API + PostgreSQL test | `a1b2c3d` | `EV-NFR-002-01` | pass |

---

## 5. How to Use This Scheme

1. **Start from the register.** Find the requirement ID in this document or `docs/requirements/register/requirements.csv`. Never invent an ID manually; new IDs are allocated by the register owner or CI tooling using the next free number.
2. **Plan work against IDs.** Every roadmap item, epic, and release note lists the requirement ID(s) it delivers. A `Must` requirement with no roadmap item is a planning gap.
3. **Design against acceptance criteria.** Reference the ID and the specific AC in ADRs, API contracts, data models, and migration plans. If the design cannot satisfy an AC, raise a CR; do not silently narrow the AC.
4. **Build and review with IDs.** PR titles or descriptions include the requirement ID. Reviewers check behaviour against the AC and key controls, especially negative cases and tenant boundaries.
5. **Write tests that name the requirement and AC.** Use the `<TEST_ID>` convention and record every mapping in `test-map.csv`. Automated tests should carry machine-readable requirement tags so CI can detect unmapped or orphaned tests.
6. **Attach evidence, not assertions.** Store reports, scans, load-test outputs, and approvals in immutable storage; record location, SHA-256, environment, commit SHA, metric/method, and verifier in `req.evidence`. A status cannot move to `Verified` without valid evidence for the current requirement version.
7. **Change through CRs only.** Clarifications get a MINOR version; behaviour, controls, AC, or priority changes get a MAJOR version and approved CR. Old versions remain readable. Evidence for changed AC becomes `stale` until re-executed.
8. **Never delete or renumber.** Withdrawn and superseded requirements stay in the register with reason and replacement links. Their IDs are retired forever.
9. **Run traceability checks in CI.** Fail the build on: invalid/duplicate IDs, `Must` rows without AC, NFRs without numeric thresholds or measurement method, unknown IDs in test/evidence links, and `Verified` requirements without valid evidence for the current version.
10. **Do not use IDs to claim compliance or certification.** `ERP-NG-005` applies: IDs and evidence support control alignment; they do not by themselves establish GDPR, SOC 2, or ISO certification.

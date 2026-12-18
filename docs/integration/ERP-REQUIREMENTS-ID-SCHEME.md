# ERP requirement ID and traceability scheme

## 1. ID convention

`<DOMAIN>-<CAPABILITY>-<NNN>` — three-digit zero-padded sequence, never reused or renumbered.

| Prefix | Domain | Capability codes |
|---|---|---|
| `FIN` | Finance & Accounting | `GL`, `AP`, `AR`, `CASH`, `FA`, `BUD`, `TAX`, `FX` |
| `HCM` | Human Capital Management | `DIR`, `PAY`, `TNA`, `PERF`, `REC`, `LRN` |
| `SCM` | Supply Chain Management | `INV`, `PROC`, `ORD`, `LOG`, `WHS`, `DEM` |
| `MFG` | Manufacturing / MRP | `BOM`, `PLN`, `WO`, `QA`, `CST`, `MNT` |
| `CRM` | Customer Relationship Management | `CON`, `PIPE`, `CAMP`, `SVC`, `QUO`, `ANL` |
| `XD` | Cross-domain requirement | `ISO` (isolation), `RBAC`, `AUD`, `WFL` (approval/workflow), `IDEM`, `OUT` (outbox), `API`, `LOC`, `PRIV`, `SEC`, `OBS`, `LE` (legal entity), `REF`, `PER` (period close) |
| `NFR` | Non-functional requirement | `PERF`, `SCALE`, `AVAIL`, `DR`, `DB`, `TLS`, `ENC`, `AUTHN`, `AUTHZ`, `AUDIT`, `COMP`, `SIZE` |
| `DEC` | Blocking decision | `D01`..`D12` |
| `NG` | Non-goal | `001`.. |

Existing numeric section anchors (e.g. "MMK is a supported default") must not be rewritten as
deletions; supersede with a new version row if the meaning changes.

## 2. Required attributes per requirement

| Attribute | Description |
|---|---|
| `id` | Stable ID per §1 |
| `title` | Short capability/requirement name |
| `statement` | Normative "shall" requirement |
| `owner` | Accountable role (not a person) |
| `priority` | Must / Should / Could |
| `phase` | Delivery phase aligned to `ERP-IMPLEMENTATION-ROADMAP.md` |
| `verification` | Test / analysis / demo / inspection |
| `acceptance_test` | Linked test case ID(s) |
| `status` | Draft / Approved / In progress / Done / Blocked-by-DEC |
| `version` | Baseline version introduced/changed |
| `blocked_by` | Decision ID(s) where applicable |

Store in a side table or YAML register keyed by ID; do not rely on prose ordering.

## 3. Traceability workflow

1. Baseline change = RFC/PR referencing requirement IDs, rationale, model impact, owner approval.
2. Roadmap phase checkboxes reference requirement IDs; no unmapped scope.
3. Design/ADR references the IDs it satisfies.
4. Every acceptance test names its requirement ID in the test id/description and CI report.
5. Evidence (test run, load-test report, restore drill record, audit report) links to both IDs.
6. DoD: implemented; automated tests incl. negative/cross-tenant cases pass; audit, idempotency and
   authorization assertions pass; migration and rollback documented; observability and runbook
   updated; threat/privacy review completed where applicable; acceptance owner signs off.

## 4. Worked example — Finance & Accounting

| ID | Capability / requirement | Verification | Blocked by |
|---|---|---|---|
| `FIN-GL-001` | Chart of accounts scoping, journal drafts/posting, trial balance, income statement, balance sheet | Test | — |
| `FIN-GL-002` | Debits equal credits; open-period/date checks; immutable posted journals; reversal workflow | Test | — |
| `FIN-AP-001` | Vendor master, invoice capture/validation, due dates, payment tracking | Test | — |
| `FIN-AP-002` | Duplicate invoice detection; approval limits; vendor/tenant scope; 3-way match to PO/receipt with tolerance and hold | Test | — |
| `FIN-AR-001` | Customer invoices, receipts/collections, aging, allocation rules, credit notes, subledger-to-GL reconciliation | Test | — |
| `FIN-AR-002` | Credit limit/hold at order and invoice; dunning/collections worklist; realized/unrealized FX gain/loss | Test | D1 (for valuation effects) |
| `FIN-CASH-001` | Bank/cash accounts, statement import, reconciliation, cash forecast, liquidity view; no silent balance adjustment | Test | — |
| `FIN-FA-001` | Asset register, capitalization, depreciation schedules, disposal; GL integration | Test | D3 |
| `FIN-BUD-001` | Versioned budgets, allocations, variance reporting, approvals; locked approved versions; SoD | Test | — |
| `FIN-TAX-001` | Effective-dated tax codes/jurisdictions; inclusive/exclusive; exemptions/withholding; posted tax immutable | Test | D8 |
| `FIN-FX-001` | FX rate types, revaluation, settlement gain/loss, rounding residual | Test | — |
| `FIN-GL-003` | Multi-entity GL, intercompany due-to/due-from, consolidation runs | Test | D5 |
| `FIN-GL-004` | Fiscal period states, close checklist, subledger gates, reopen dual approval, year-end carry-forward | Test | D7 |

## 5. Worked example — Manufacturing / MRP

| ID | Capability / requirement | Verification | Blocked by |
|---|---|---|---|
| `MFG-BOM-001` | Multi-level BOMs, revisions, operations, work centers; effective dates; cycle detection | Test | — |
| `MFG-PLN-001` | Master schedule, capacity and material requirements; time-phased demand; finite/infinite policy | Test | — |
| `MFG-WO-001` | Release/execute/complete orders, shop-floor reporting, material issue/return, labor capture, controlled transitions | Test | — |
| `MFG-WO-002` | Subcontracting (issue to vendor, vendor WIP, receipt reconciliation, service cost) and backflush with scrap factor | Test | — |
| `MFG-QA-001` | Inspection plans, results, non-conformance, corrective actions, lot/serial traceability, quarantine/release authority | Test | — |
| `MFG-QA-002` | Sampling plans (AQL/zero-accept), certificates, disposition; maintenance spare-parts linkage | Test | — |
| `MFG-CST-001` | Standard/actual costs and variances; approved cost method; reconciliation to GL; no implicit costing policy | Test | D1 |
| `MFG-CST-002` | WIP accounting by order/operation, variance analysis, lot genealogy reconciliation | Test | D1 |
| `MFG-MNT-001` | Preventive schedules, maintenance work orders, downtime; asset history; safety and downtime audit | Test | — |

## 6. Worked example — NFR and cross-domain rows

| ID | Requirement | Verification |
|---|---|---|
| `NFR-PERF-001` | p95 ≤ 200 ms, p99 ≤ 500 ms for standard operations on reference dataset, ≤ 1% errors | Load test |
| `NFR-SCALE-001` | 100 req/s mixed, 200 concurrent sessions, hot-tenant test, no lost updates/cross-tenant leakage | Parallel API/PostgreSQL test |
| `NFR-AVAIL-001` | 99.9% monthly API availability; error-budget alerts | Probes + incident review |
| `NFR-DR-001` | RTO ≤ 4 h, RPO ≤ 15 min; quarterly restore drill, annual failover exercise | Restore drill evidence |
| `NFR-TLS-001` | TLS 1.3 mandatory; TLS 1.2 only by time-boxed exception; HSTS ≥ 1 year | Config scan + TLS tests |
| `NFR-ENC-001` | AES-256 at rest via KMS keys; rotation ≤ 365 days; sensitive-field envelope encryption | Config + rotation log + decrypt test |
| `NFR-AUTHN-001` | OIDC + PKCE; JWT TTL ≤ 15 min; RS256/ES256 allowlist; JWKS rotation overlap | Negative/rotation tests |
| `NFR-AUTHZ-001` | Forced RLS on all tenant tables; NOBYPASSRLS runtime role; cross-tenant negative tests | Catalog coverage + negative tests |
| `NFR-AUDIT-001` | Append-only/hash-chained audit with mandatory event set and redacted metadata | Privilege/trigger + completeness tests |
| `NFR-COMP-001` | Compliance register, annual review, quarterly control tests, annual independent assessment | Mapping register + report |
| `XD-ISO-001` | Tenant context derived from verified identity on all execution paths; workers/webhooks included | Negative tests per path |
| `XD-OUT-001` | Transactional outbox, at-least-once delivery, idempotent consumers, DLQ + replay runbook | Integration tests + lag monitoring |
| `XD-IDEM-001` | Tenant+actor+route key scope, request hash, replay/409 semantics, retention ≥ 24 h (7 d financial) | Contract tests + pruning test |
| `XD-WFL-001` | Shared versioned workflow engine, append-only transition history, approval matrix + SoD | Transition/permission tests |
| `XD-API-001` | `/api/v1` versioning, cursor pagination bounds, rate limit 429 + Retry-After, OpenAPI contract | Contract + rate-limit tests |

## 7. Using the scheme

- Add the `ID` column to §1–§3 tables in the baseline on approval, referencing this file for the
  first assigned values.
- Never reuse an ID; supersede with a version bump and keep the old row visible in the register.
- CI check: every requirement ID in the register maps to at least one test ID, and every roadmap
  phase item references at least one requirement ID (with an explicit exception list).

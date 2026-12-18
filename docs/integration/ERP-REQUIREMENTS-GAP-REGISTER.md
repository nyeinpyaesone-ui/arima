# ERP requirements — domain gap register

Evidence base: repository head `8ef78e7`, `docs/integration/ERP-DOMAIN-REQUIREMENTS.md`,
`docs/operations/business-modules.md`, `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md`.
Severity is value-of-gap; "Blocked-by" references the §5 decision register.

## Finance & Accounting

| Domain | Capability | Gap description | Missing control / required behavior | Severity | Blocked-by |
|---|---|---|---|---|---|
| Finance | GL — Period close | Period tables exist (`0004`, `0006`) but no close checklist, subledger gates, snapshot, controlled reopen or carry-forward. | One fiscal calendar per legal entity; period states Open → Closing → Closed → Reopened-with-approval; checklist with owners/dependencies/evidence; subledger (AR/AP/Inventory/FA/Payroll) reconciliation gates; immutable close snapshots; dual-approved reopen with reason and audit; controlled year-end carry-forward. | High | D7 |
| Finance | GL — Multi-entity / intercompany / consolidation | No legal-entity, intercompany or consolidation model exists in code or migrations. | Entity-scoped postings; intercompany partner accounts and mirrored documents with due-to/due-from netting; consolidation with translation, eliminations, minority interest and approved immutable runs. | High | D5 |
| Finance | Multi-currency / FX | No exchange-rate, revaluation or FX gain/loss code/tables; only a default `currency` column (MMK). | Transaction/functional/reporting currency amounts, effective-dated rate types, missing/stale rate blocks posting, period-end revaluation and settlement gain/loss with residual account. | High | — |
| Finance | Tax | No tax code/rate/jurisdiction tables or determination logic. | Effective-dated tax codes, inclusive/exclusive pricing, exemptions/withholding with certificate refs, tax frozen on posted documents, return extracts reconciled to GL control accounts. | High | D8 |
| Finance | AP — Three-way match / payments | No PO–receipt–invoice matching, mismatch hold or dual-approval payment runs; vendor bank-detail change verification absent. | 3-way match with tolerances and exception approval before payment; batched payment runs with dual approval; bank-detail change verification; debit notes/supplier returns. | High | — |
| Finance | AR — Credit, collections, FX | Credit-limit columns exist on customer master but no enforcement/hold; no dunning worklist, promise-to-pay, write-off approval, or FX gain/loss. | Credit check at order and invoice, exposure view, collections/dunning schedules, write-off approval, realized/unrealized FX posting and revaluation. | High | — |
| Finance | Budgeting — Budget control | Budgeting is described as versioned reporting; no encumbrance/commitment check before spend. | Budget check at requisition/PO/invoice with controlled override approval, commitment tracking, variance reporting and locked approved versions. | Medium | — |
| Finance | Fixed Assets — policy | Register/capitalization/depreciation/disposal exist in scope but policy decision is pending. | Effective-dated depreciation policy and bands, component policy, disposal approval, GL integration; requirements remain Draft until D3 is decided. | Medium | D3 |
| Finance | Cash — forecast and matching | Bank statement import and exact-match reconciliation exist; the baseline already requires a cash forecast and liquidity view, but matching rules and detailed forecast qualification remain unspecified. | Configurable matching rules with exception handling; define forecast inputs, horizon and liquidity views; no silent balance adjustment; reconciliation audit. | Medium | — |

## Human Capital Management

| Domain | Capability | Gap description | Missing control / required behavior | Severity | Blocked-by |
|---|---|---|---|---|---|
| HCM | Employee Directory — positions and org history | Org hierarchy and effective-dated changes are named, but no positions, headcount control, reporting-line history, transfers/reorgs, or future-dated changes. | Positions with job/grade/cost center/headcount/incumbent; effective-dated and future-dated org changes with as-of history; change approval; manager hierarchy/org chart. | Medium | — |
| HCM | Payroll — GL posting | Payroll has gross-to-net, tax withholding and payslips, but no payroll→GL journal, liability/accrual mapping or reconciliation to payroll register. | Balanced GL journal by entity, cost center and account; tax/statutory liability and accrual mapping; reversal; reconcile to payroll register before posting; immutable finalized payroll. | High | D2 |
| HCM | Payroll — benefits and disbursement | Benefits are named but no plan/eligibility rules, contributions, carrier files; no payment-file generation, dual approval or bank-detail verification. | Benefits plan/eligibility, employee/employer contributions, deductions, carrier files, effective dates; payment files with dual approval and bank-detail change verification. | Medium | D2 |
| HCM | Payroll — jurisdiction rules | Tax withholding is required but jurisdiction, statutory tables, filing calendar and remittance reporting are undecided. | Requirements remain Draft until D2 records jurisdictions, statutory update register, liability and audit exposure. | High | D2 |
| HCM | Time & Attendance — rules detail | Timesheets/leave/shifts/overtime are named, but no shift scheduling, leave accrual/balance rules, holiday calendars or approval/correction audit detail. | Tenant-configurable leave accrual and carry-over rules, shift/roster scheduling, timezone-aware overtime policy, approval chain and correction history. | Medium | — |
| HCM | Recruitment — privacy lifecycle | Applicant privacy, retention and consent are named generically; no data-subject export/deletion workflow, retention timers or hiring-decision audit. | Applicant consent capture with proof, retention automation, DSAR export/delete workflow, access logging, onboarding task handoff with audit. | Medium | D4 |
| HCM | Learning — evidence audit | Courses/enrollments/certifications and expiry are named; no assessment evidence storage, verification or recertification workflow. | Certificate evidence with expiry alerts, completion/assessment audit trail, recertification triggers, revoke/reissue history. | Low | — |

## Supply Chain Management

| Domain | Capability | Gap description | Missing control / required behavior | Severity | Blocked-by |
|---|---|---|---|---|---|
| SCM | Inventory — Lot/serial/expiry | The baseline already requires lot/serial traceability and quarantine/release authority; remaining gaps are expiry/shelf-life, detailed inventory genealogy/handling, and wiring existing multi-UoM conversions into stock transactions. | Add expiry/retest/shelf-life with FEFO/FIFO; detailed bidirectional genealogy and handling across receipt/issue/transfer/count/return; enforce UoM conversion in stock/order flows; retain evidence per the approved retention policy. | High | D4 (retention) |
| SCM | Inventory — Cycle counts and adjustments | Physical inventory/cycle counting absent: no scheduling, blind counts, stock freeze, tolerance/recount or adjustment approval. | Schedule cycle counts by item/location/ABC; freeze or track movements in the count window; blind counts and recounts outside tolerance; independent approval above threshold; retain count and adjustment evidence. | High | — |
| SCM | Inventory — Transfers and negative stock | Stock transfers exist as a partial slice; no in-transit location, two-step dispatch/receipt discrepancy, or explicit negative-stock prohibition policy. | Two-step transfers with in-transit visibility, discrepancy handling, reservations/allocations and configurable prohibition of negative stock. | Medium | — |
| SCM | Order Management — Tax snapshot on orders | Quotes/orders do not require stored tax determination or controlled recalculation, so tax can change between order acceptance and invoice. | Snapshot jurisdiction/code/rate/exemption/amount on each quote/order line at acceptance; recalculate only via versioned amendment with reason; carry snapshot to billing; report differences. | High | D8 |
| SCM | Order Management — Pricing, discounts, returns | No price lists, discounts/rebates, overrides, returns/RMA, disposition or credit-note linkage. | Price lists by customer/group/channel/currency with effective dates; tier discounts/promotions; approval-limited overrides; price snapshot on lines; RMA with receipt/inspection/disposition and credit-note/refund linkage. | High | — |
| SCM | Procurement — Vendor onboarding and scorecards | Vendor master has price history but no qualification onboarding, legal/bank verification, suspension controls or scorecard. | Gate activation on documented legal, tax, bank-detail and sanctions/conflict checks; periodic revalidation; suspend on expired credentials unless exception approved; score from delivery/quality/price/return data. | Medium | — |
| SCM | Procurement — RFQ and tendering | Supplier selection/POs named but no RFQ/RFP, sealed responses, normalized bid comparison, award approval or conflict-of-interest attestation. | Create RFQs from approved requisitions; invite qualified suppliers; capture sealed/versioned responses; normalized comparison; conflict attestation and award approval before PO; retain bid history. | Medium | — |
| SCM | Logistics — Freight and landed cost | No freight/landed-cost capture, allocation to receipts/orders, capitalization or carrier invoice reconciliation. | Capture freight/duty/other landed costs by shipment; allocate to lines on configured basis; post to inventory and variance accounts; reconcile carrier invoices with exception approval. | Medium | D1 |
| SCM | Procurement — PO amendments and supplier returns | No PO revision history, supplier returns or debit notes. | PO amendments with version history and approval; supplier returns/debit notes linked to receipt and AP. | Medium | — |

## Manufacturing / MRP

| Domain | Capability | Gap description | Missing control / required behavior | Severity | Blocked-by |
|---|---|---|---|---|---|
| MFG | Costing — WIP and variance | Costing names an approved method and GL reconciliation, but not WIP accumulation, material/labor/overhead absorption, variance calculation or settlement. | Accumulate material/labor/overhead in WIP by production order; compute usage/yield/rate/efficiency variances; settle WIP to finished goods and variance accounts; reconcile WIP and variance to GL by period. | High | D1 |
| MFG | Quality — Lot genealogy | Lot/serial traceability stated as a control, but as-built genealogy for consumed components, co/by-products, rework and returns is not required. | Record forward/backward genealogy from production receipts and consumption incl. splits, merges, rework, co/by-products, returns; trace queries for quality/recall; retain for legal period. | High | D4 |
| MFG | Work Orders — Subcontracting | No subcontract production flow for component/tooling issue, ownership, service PO, finished-goods receipt, scrap/returns or cost capture. | Subcontract production orders linked to service POs; track company/supplier-owned components and tooling issued/consumed/returned; record receipt/scrap/yield; include subcontract charges in order cost. | High | — |
| MFG | Work Orders — Backflush, scrap, yield | Manual issue/return only; no backflush, scrap/yield factors, co/by-products, rework or shortage override controls. | Backflush by BOM/operation with scrap/yield factors; approval+reason to override shortages/scrap; record rework and co/by-product outputs; reconcile consumed vs expected by order. | Medium | — |
| MFG | Production Planning — Capacity calendars | Capacity policy names finite/infinite but no work-center calendars, shifts, holidays, efficiency/capability or load-vs-capacity evidence. | Effective-dated work-center calendars, available capacity, efficiency/capability; schedule respecting shifts/holidays; flag overloads/infeasibilities; retain plan capacity snapshot. | Medium | — |
| MFG | Quality — Sampling plans and AQL | Inspection plans/results exist but no sampling standards, AQL/sample-size rules, accept/reject numbers, severity or switching. | Effective-dated sampling plans; derive sample size and accept/reject from AQL, lot size, inspection level; normal/tightened/reduced switching; authorized release for rejected/quarantined lots. | Medium | — |
| MFG | Maintenance — Spare parts and preventive triggers | Maintenance has schedules/asset history but no spare-parts linkage, reservations, consumption or preventive generation from calendar/runtime/meter. | Generate preventive work from calendar/runtime/meter triggers; reserve/issue/return spare parts to asset work order; post labor/material cost to asset history. | Medium | — |
| MFG | BOM and Routings — revision change control | Effective dates, cycle detection and revision control are named; no approval/obsoletion workflow, effectivity overlap prevention or where-used impact analysis. | Require approval before BOM/routing revision becomes effective; reject overlapping effectivity; where-used query; obsoleted revisions immutable and retained. | Medium | — |

## Customer Relationship Management

| Domain | Capability | Gap description | Missing control / required behavior | Severity | Blocked-by |
|---|---|---|---|---|---|
| CRM | Contacts — Per-channel consent | Consent named generally, but no per-channel, purpose-specific capture with proof, expiry, revocation or enforcement across campaigns/email/service. | Record consent/preferences per person, channel, purpose with source, timestamp, evidence, expiry; enforce at campaign/email/call/service; propagate revocation to integrations immediately; immutable consent history. | High | D4 |
| CRM | Contacts — Duplicate detection and merge | No duplicate detection, identity resolution, merge survivorship or reversible merge for accounts/contacts/leads. | Detect probable duplicates on configurable rules at create/import; review before merge; documented field-level survivorship; preserve source records; audit merge/split for reversal. | High | — |
| CRM | Quotes — Offer and contract lifecycle | Quotes have versioning/approval but no acceptance-to-contract, e-signature, contract repository, obligations, renewals/amendments or order linkage. | Convert accepted quote version to contract/order without re-keying; control contract versions/approvals/signatures/effective/expiry/renewals; track obligations/amendments; link orders/invoices to governing contract. | High | — |
| CRM | Sales Pipeline — Territories, routing, lead scoring | Stages exist but no effective-dated territories, assignment rules, response SLA or explainable scoring/qualification. | Effective-dated territories and assignment rules; route new leads with tracked response SLA; versioned explainable scoring/qualification; override only with reason and audit. | Medium | — |
| CRM | Contacts — Email and calendar sync | No mailbox/calendar sync, message/event linkage, directionality controls, consent enforcement or deletion audit. | Sync authorized mailboxes/calendars with configured directionality; link messages/events to contacts/accounts/opportunities; enforce consent/suppression before send; limit content capture to policy; audit sync changes incl. deletions. | Medium | — |
| CRM | Contacts — Data import | No governed bulk import with mapping, validation, dedupe, consent/ownership preservation, dry run or rollback. | Governed imports with field mapping, validation, dedupe, consent/source/ownership preservation, dry-run preview, batch error reporting, auditable/reversible load batches. | Medium | — |

## Platform / conformance gaps (repo evidence)

| Domain | Gap | Proposed wording / action | Severity |
|---|---|---|---|
| Platform | Audit request ID not populated (`trace_id` in `contract.rs`, no middleware) | Add request-id/correlation middleware and populate audit + error envelope; structured JSON logs. | High |
| Platform | No `/metrics` endpoint; traces/SLOs not implemented | Add metrics contract (or safe endpoint), RED/USE dashboards and alerts tied to NFR targets. | Medium |
| Platform | Approval logic duplicated in `supplier_advances.rs` and `ai_agent.rs` | Introduce shared workflow/approval engine before more domains hand-roll approval fields. | High |
| Platform | `idempotency_keys` has no automated pruning schedule | Schedule the existing bounded, tenant-scoped operator pruning function; preserve its 30-day minimum and completed-record/AI-history safeguards. | Medium |
| Platform | CI has no dependency/image vulnerability scan | Add cargo-audit/trivy (or equivalent) stage; block critical/high unresolved findings. | Medium |
| Platform | Outbox replay manual only; `integrations.outbox.reconcile` permission unused | Automate audited replay tooling and add lag/backlog alerts. | Medium |

## Top 10 priorities

1. **Period close and subledger reconciliation (Finance)** — Without close checklists, reconciliation gates and controlled reopen, no ledger or downstream report is verifiably complete.
2. **Multi-currency and FX (Finance)** — Currency errors propagate through AP, AR, inventory, payroll and consolidation; no rate or revaluation requirements exist today.
3. **Tax determination and order tax snapshot (Finance/SCM)** — Statutory exposure and billing disputes remain unmanaged until tax is computed from effective-dated rules and frozen on source documents.
4. **Three-way match of AP invoices to PO and receipt (Finance)** — Core control against overpayment, duplicate payment and procurement fraud.
5. **Credit limits and exposure holds (Finance)** — Order release has no connection to customer credit risk.
6. **Payroll-to-GL posting and tax reconciliation (HCM)** — Payroll is a material liability; accuracy cannot be proven to Finance without posting/reconciliation controls.
7. **Budget control and encumbrance (Finance)** — Budgets remain reporting-only until commitments and actuals are checked before spend is committed.
8. **Inventory lot, serial, expiry and stock status (SCM)** — Product safety, quarantine, FEFO and recall readiness depend on stock identity the model does not require.
9. **WIP and manufacturing variance accounting (Manufacturing)** — Inventory, COGS and margin reporting stay unreliable until WIP absorption, variance and settlement rules exist; blocked on D1.
10. **Per-channel consent and suppression (CRM)** — Privacy compliance and cross-channel enforcement fail if consent is captured only at contact level without purpose, proof and revocation propagation.

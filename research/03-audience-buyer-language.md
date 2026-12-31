# 03 — ICP pains, buyer/user language, objections and triggers

- **Date:** 2026-12-31
- **Pipeline phase:** 1 (research), worktree `arima-arch-alignment`
- **Important:** every "verbatim-style" phrase in this file is a **synthesized hypothesis** built
  from repo positioning and general SMB ERP patterns. **None are real customer quotes, reviews or
  testimonials.** Do not publish them as quotes or attribute them to anyone. Validate with real
  interviews and replace (with consent/attribution rules) before marketing use.
- **Evidence basis:** `POSITIONING.md`, `PROJECT.md`, `ROADMAP.md`,
  `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`,
  `docs/software/architecture/module-ownership.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`,
  `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md`, `docs/software/user/USER-GUIDE.md`.
- **Confidence:** `Low` for persona phrasing/motivations until validated; `Med` for capability
  constraints derived from repo docs; `High` for repo-stated limits.

## 1. ICP segments and roles

| Segment | Primary economic buyer | Daily users | Success looks like | Confidence |
|---|---|---|---|---|
| Multi-branch distributor | Owner / managing director, finance controller | Purchasing, warehouse, sales, accounts | Stock matches ledger per branch; month-end closes on time; audit trail exists | Med (segment), Low (language) |
| Multi-outlet retailer / chain | Owner / operations manager | Store managers, cashiers, central purchasing, accounts | Daily POS cash/session closes reconcile; central stock view; no manual re-keying | Med |
| Light manufacturer | Owner / plant manager, finance lead | Planner, storekeeper, production supervisor | BOM → work order → material issue trace; purchasing and stock in one place | Med |
| Implementer / engineering evaluator | CTO, integration lead, ERP consultant | Developers, DBAs, implementation staff | Clean API contract, safe multi-tenancy, documented architecture, deployable topology | Med |

Initial currency/region context is MMK (`POSITIONING.md`, `ERP-DOMAIN-REQUIREMENTS.md`), with
branches/warehouses as the organizing unit. Repo evidence for pain: disconnected spreadsheets/tools
cause stock and ledger drift and manual audits (`POSITIONING.md`).

## 2. Pains by role (hypotheses)

### 2.1 Owner / operator
- Cannot trust the stock number or the profit number without calling three people.
- Branch staff keep local spreadsheets; head office sees numbers late or wrong.
- Month-end and audits consume days of reconciliation; auditors ask for paper trails.
- Feels locked into whichever accounting package the accountant chose, with no operational link.
- Worries about staff seeing other branches'/tenants' data, or ex-staff retaining access.

### 2.2 Finance controller / accountant
- Sales/POS totals, stock movements and the ledger do not agree; manual journals patch gaps.
- Posted documents get edited or deleted, destroying audit history.
- Rounding on large MMK amounts or unit conversions produces unexplained cents/kyat differences.
- Period close has no hard gate; late postings change already-reported numbers.
- Supplier invoices, goods receipts and POs matched by hand (repo has three-way match intent,
  `ERP-IMPLEMENTATION-ROADMAP.md` historical note).

### 2.3 Branch / warehouse manager and purchasing
- Requests arrive on chat/phone; no clean purchase-order approval or receipt trace.
- Transfers between branches/warehouses are informal and quantities drift.
- Over-receipts, partial receipts and returns are handled ad hoc.
- Cannot see what is reserved vs available across locations (repo: inventory reservations,
  transfers, cycle counts exist; picking/bins do not — `module-ownership.md`).

### 2.4 Store / POS staff
- Session close and cash counting are manual; cash vs tender totals unclear.
- Non-cash payments accepted without settlement verification are a risk (repo: POS manual
  acceptance restricted to cash only — `module-ownership.md`/roadmap). No card/mobile-wallet
  settlement, refunds or receipts printing yet.

### 2.5 Implementer / engineering evaluator
- Most SMB ERPs are hard to integrate cleanly and have undocumented cross-module writes.
- Wants an API contract, idempotent mutations, predictable webhook delivery, tenant isolation that
  does not rely on app code alone.
- Concerned about stack risk (Rust rarity) and whether tests/CI evidence is real.
- Needs to know exact scope gaps before promising a client a rollout.

## 3. Synthesized voice-of-customer phrasing (hypotheses — NOT quotes)

Label each as invented-style problem phrasing, not real speech. Useful for message testing:

- **Stock/ledger drift:** "Our store stock and the warehouse spreadsheet never match at month end."
- **Reconciliation tax:** "We spend the first week of every month figuring out why sales, stock
  and the books disagree."
- **Multi-branch blindness:** "I can't see what's actually on hand in each branch without calling
  the branch."
- **Spreadsheet fragility:** "One wrong cell in the stock sheet and we order the wrong thing."
- **Audit panic:** "When the auditor asks who changed this invoice, we have no answer."
- **Rounding distrust:** "The totals are off by small amounts and nobody knows where they went."
- **Tool sprawl:** "We run POS in one app, purchases in another, and accounting somewhere else."
- **Transfer confusion:** "Transfers between branches happen on paper and get entered days later."
- **Access risk:** "I don't know who can see other branches' numbers or payroll."
- **Upgrade fatigue:** "Every customization breaks when the vendor upgrades."
- **Evaluation language:** "I need to know the API is real, multi-tenancy is enforced, and the
  accounting math is exact before I recommend it."
- **Honesty check:** "Tell me what it does NOT do yet, so I don't sell the client something false."

Translate validated phrases to Burmese later with native review; do not auto-translate and publish.

## 4. Objections and honest counter-positions

| Objection (hypothesis) | Why buyer says it | Honest position today (repo-grounded) | Confidence |
|---|---|---|---|
| "Why not free Odoo/ERPNext?" | Free/known/broad features | ARIMA is pre-commercial; differentiates on PostgreSQL forced-RLS multi-tenancy, exact-decimal core, OpenAPI, modular monolith. Not a full feature replacement yet. | Med |
| "Is Rust/Axum ERP mature enough?" | Unknown stack, hiring/support risk | One Rust/Axum modular monolith, 14 modules, qualification CI, explicit gaps; production still Python compatibility runtime, cutover gated. | High (repo) |
| "Where are payroll, tax, fixed assets, costing?" | Standard ERP checklist | Explicitly post-MVP/anti-goal until scoped (`POSITIONING.md`, `module-ownership.md`). Don't claim them. | High |
| "Where is the real UI/mobile app?" | Demo expectation | Browser client is a static dependency-free preview with manual OIDC token; not a production SPA/session product. | High |
| "Who supports/implants it?" | SMBs buy outcomes not code | No channel/support docs yet; implementation partner/evaluator path is the near-term buyer. | High (gap) |
| "Can it import our Excel/old system?" | Migration fear | No migration tooling documented in scope; must be scoped before promising. | Med |
| "Is it cloud or self-hosted?" | Data control/IT capacity | Designed as four containers (Rust Core, PostgreSQL, outbox worker, frontend); local/dev verified in repo docs, staging blocked/non-deployable, production on Python runtime. | High |
| "Does it handle MMK/Myanmar tax and payments?" | Local compliance | MMK is default currency context, exact `NUMERIC`; no tax engine/FX policy/payment-provider settlement implemented. Verify localization expectations. | High (gap) |
| "What does it cost?" | Budget | No billing/subscription/pricing exists; internal/self-hosted platform. Pricing needs owner decision. | High |
| "Can we trust the security/compliance claims?" | Risk | RLS, RBAC, audit, idempotency designed and tested in repo; GDPR/SOC2/ISO are control obligations, **not** certified claims (`ERP-DOMAIN-REQUIREMENTS.md`). | High |

## 5. Buying triggers (hypotheses to test)

1. **Pain spike:** stock/ledger mismatch found in audit, tax review, or after opening a new branch.
2. **Growth event:** adding a warehouse/branch/outlet, or SKU count outgrowing spreadsheets.
3. **Tool breakup:** incumbent vendor price hike, forced cloud migration, or end-of-support of a
   local/legacy POS or accounting package.
4. **Trust event:** staff turnover, access leak worry, or an auditor requesting an audit trail.
5. **Integration initiative:** needs an API/webhooks to connect e-commerce, POS, mobile wallets or a
   data warehouse — where OpenAPI + outbox + idempotency matter.
6. **Implementation partner evaluation:** consultant/engineering team seeking a self-hostable,
   PostgreSQL-native platform to standardize clients on.
7. **Data-residency/self-hosting mandate:** buyer cannot or will not use US-owned SaaS.

## 6. Disqualifying/anti-fit signals

- Single-location micro-retail that only needs a cash register.
- Payroll-first or statutory-tax-first buyer needing Myanmar tax/payroll now.
- Buyer requiring instant self-serve signup, credit card billing, or production SSO today.
- Enterprise procurement expecting SOC 2/ISO certificate, 24/7 vendor support and SLA contract.
- Free-only Odoo/ERPNext seeker comparing only price/feature counts.
- Buyer needing advanced manufacturing (costing, QC, maintenance, MRP scheduling) or fixed assets
  as day-one blockers.

## 7. Validation plan (next step, not yet done)

- Run 10–15 ICP interviews across the three owner segments plus 3–5 implementers/evaluators.
- Capture real phrasing with consent; replace §3 hypotheses and record interview notes separately.
- Test three message angles: (a) "stock and books that always agree across branches",
  (b) "exact-decimal audit-ready ERP core", (c) "self-hostable, API-first multi-tenant ERP".
- Watch which objection appears first and whether it is capability, trust, price or channel.
- Keep all public copy free of invented quotes, customer counts, logos, metrics or compliance
  certifications.

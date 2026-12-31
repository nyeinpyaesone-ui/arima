# 02 — Keyword and search-demand hypothesis map

- **Date:** 2026-12-31
- **Pipeline phase:** 1 (research), worktree `arima-arch-alignment`
- **Status:** **ALL keyword clusters, volumes and intent rankings below are HYPOTHESES.** No live
  keyword tool (Google Ads Keyword Planner, Ahrefs, SEMrush, Search Console) was queried. No search
  volumes, CPCs, competition scores or rankings are asserted. Do not paste any number from this file
  into external copy.
- **Evidence basis:** `POSITIONING.md`, `PROJECT.md`, `ROADMAP.md`,
  `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`,
  `docs/software/architecture/module-ownership.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`. Directional reasoning from public
  knowledge of how SMB ERP buyers search; `Low` confidence unless validated.
- **Goal:** define buyer search clusters and intent so later phases can validate demand cheaply,
  then build landing/SEO/paid tests only behind the buyer-fit filter in §4.

## 1. How these hypotheses were derived

1. From the ICP in `POSITIONING.md`: multi-branch distributors, retailers and light manufacturers,
   initial MMK context, plus implementation/engineering evaluators.
2. From the category shelf in `POSITIONING.md`: "modular ERP / business operations platform
   (procurement, inventory, sales, POS, finance) for multi-tenant deployments".
3. From the differentiators: multi-tenant/self-hosted PostgreSQL core, exact-decimal integrity,
   OpenAPI `/api/v1`, outbox, 14-module modular monolith, four-container topology.
4. From the honest limits: partial modules, static preview, no billing/self-serve signup, no
   localization/tax/payroll yet — which constrains which queries we can honestly answer.

Every cluster below gets a **confidence** and a **fit verdict**: `FIT-NOW` (we can serve a useful
answer/landing page today), `FIT-LATER` (capability gap must close first), `LOW-PRIORITY`,
`DO-NOT-TARGET`.

## 2. Cluster map (hypotheses only)

| # | Cluster (hypothesis) | Illustrative query stems (not volume-checked) | Likely intent | Funnel stage | Fit | Confidence |
|---|---|---|---|---|---|---|
| C1 | Generic SMB ERP | "ERP software for small business", "best ERP for small business", "small business ERP system" | Commercial research, feature comparison | Mid | LOW-PRIORITY / FIT-LATER | Low |
| C2 | Open-source / self-hosted ERP | "open source ERP", "self hosted ERP", "free ERP with inventory and accounting", "ERPNext alternative", "Odoo alternative" | Commercial investigation, DIY/technical | Mid | FIT-NOW (technical evaluators) | Low |
| C3 | Inventory + POS + accounting bundle | "inventory and POS software", "POS software with accounting", "retail POS and inventory system", "stock and accounting software" | Commercial, high buyer pain | Mid-early | FIT-NOW (retail/distribution) | Low |
| C4 | Multi-branch / multi-warehouse | "multi warehouse inventory software", "multi branch inventory management", "ERP for multiple branches", "warehouse transfer software" | Commercial, qualified by scale | Mid | FIT-NOW (core wedge) | Low |
| C5 | Distributor / wholesaler ERP | "ERP for distributors", "wholesale distribution software", "purchase order and inventory software" | Commercial, vertical | Mid | FIT-LATER (partial procurement/inventory) | Low |
| C6 | Light manufacturing / BOM | "small manufacturer ERP", "BOM and work order software", "MRP for small business", "light manufacturing inventory software" | Commercial, vertical | Mid | FIT-LATER (no completion/costing) | Low |
| C7 | Myanmar / MMK context (English) | "ERP software Myanmar", "accounting software Myanmar", "POS software Myanmar", "inventory software Myanmar", "MMK accounting software" | Commercial, local | Mid | FIT-LATER (localization gap) | Low |
| C8 | Myanmar context (Burmese-language) | Burmese stems for "accounting software", "POS", "inventory/stock", "ERP" (to be collected with native research — none guessed here) | Commercial, local | Mid | FIT-LATER | Low |
| C9 | API-first / headless / developer | "ERP REST API", "headless ERP", "open source ERP API", "inventory API for developers", "ERP with OpenAPI" | Technical evaluation, integration | Early/mid | FIT-NOW (openapi `/api/v1`) | Low |
| C10 | Rust / modern stack (niche) | "Rust ERP", "Axum ERP", "ERP written in Rust" | Navigational/novelty, developer | Early | LOW-PRIORITY (tiny, but strong technical signal) | Low |
| C11 | Multi-tenant / ERP security | "multi tenant ERP", "ERP with row level security", "secure multi tenant inventory" | Technical/implementation evaluator | Early | FIT-NOW (forced RLS story) | Low |
| C12 | Migration / replacement | "Odoo alternative for multiple branches", "Excel to ERP inventory", "replace spreadsheets with ERP", "ERPNext vs Odoo" | Commercial comparison | Mid/late | FIT-LATER (needs migration path) | Low |
| C13 | Finance / ledger integrity | "inventory accounting reconciliation", "stock ledger software", "ERP with audit trail", "exact decimal accounting software" | Problem-aware research | Early/mid | FIT-NOW (audit/exact NUMERIC) | Low |
| C14 | POS hardware/operations (edge) | "retail POS cash reconciliation", "POS session close software", "barangay/duka POS" (regional variants) | Commercial/operational | Mid | LOW-PRIORITY (POS gaps: payments/refunds) | Low |

### 2.1 Note on C7/C8 (localized demand)

Local-language demand for POS/accounting may be substantial relative to English ERP queries; that
is a hypothesis, not measured. Capturing Burmese queries requires native-language keyword research
and content, which this repo does not have yet and which must not be invented. Treat English
Myanmar queries and Burmese queries as separate validation tracks.

### 2.2 Note on C2 and C10 (intent mismatch risk)

"open source ERP" and "Rust ERP" queries skew technical or free/DIY-focused. They may bring
evaluators and implementers (valuable for feedback and partnerships) rather than paying owners.
Filter them through §4 before counting them as demand.

## 3. Buyer intent and landing-target hypotheses

| Cluster | What the searcher likely wants | Honest answer we could publish today | Target/content hypothesis |
|---|---|---|---|
| C3/C4 | Connected stock/POS/accounting across branches | Architecture proof, module map, honest gap list, protected preview | Landing: "Multi-branch inventory + POS + accounting on one exact-decimal core"; demo request |
| C2/C10/C11 | Open source/self-host/stack details | Four-container topology, RLS, OpenAPI, qualification CI | Technical landing + docs deep-link; developer waitlist |
| C5/C6 | Vertical workflow depth | Honest "partial / post-MVP" note | Collect demand signal/waitlist only; no feature promise |
| C7/C8 | Localized accounting/POS/tax | No local tax/payroll; positioning only | Hold until localization decision; do not run ads |
| C9/C11 | API/OpenAPI/tenant isolation details | `/api/v1` OpenAPI contract, RLS, outbox | Developer docs page; integration partner CTA |
| C12/C13 | Fix spreadsheets/reconciliation/audit | Problem framing + roadmap honesty | Educational comparison page; no "vs" claim without verified facts |

## 4. Buyer-fit filter (apply before counting a keyword/lead as demand)

A query or lead qualifies only if **all** apply:

1. **Business shape:** multi-branch, multi-warehouse, or multi-outlet operations (or an implementer
   serving such clients). Single-till shops are not the ICP.
2. **Scope overlap:** need at least two of procurement, inventory/warehouse, sales/fulfillment,
   POS, finance/treasury connected — not payroll-only, tax-only or CRM-only.
3. **Deployment fit:** open to self-hosted/API-first/partner-implemented, or evaluating architecture
   (not requiring instant self-serve SaaS signup, which does not exist).
4. **Currency/region fit:** MMK/Myanmar operations or willing to run a multi-currency pilot
   (`POSITIONING.md`; `ERP-DOMAIN-REQUIREMENTS.md` says MMK is a default, not hard-coded).
5. **Honest-capability fit:** does not require features listed as gaps (payroll, tax engine, fixed
   assets, costing/valuation, picking/bins, quotes, CRM analytics, card/mobile payment settlement)
   as a day-one blocker — or is an early design partner willing to wait.

Disqualifiers (mark as unqualified, still record): free-only/Odoo-clone seekers, single-location
retail needing only a cash register, buyers needing statutory Myanmar tax/payroll today, anyone
expecting a managed cloud login with no setup/token.

## 5. How to validate later (no live data exists now)

1. **Google Search Console** — after any public surface (docs site or landing page) exists and is
   verified: capture queries, impressions, CTR, pages by cluster over ≥4–8 weeks.
2. **Google Ads Keyword Planner / Bing Webmaster** — get regional volume bands, CPC, competition
   for C1–C13, split by Myanmar vs Singapore/regional vs global; never publish raw figures without
   owner approval.
3. **Competitor SERP reconnaissance** — inspect what Odoo, ERPNext, Zoho, local vendors and
   comparison/affiliate sites rank for; note content gaps without copying claims.
4. **Landing-page experiments** — one page per wedge (C3/C4, C9/C11, C13) with a single CTA
   (demo/design-partner request); measure qualified leads after the §4 filter.
5. **Native-language research** — have a Burmese-speaking researcher collect local query stems and
   ad copy before any C8 work; do not machine-translate placeholders into public pages.
6. **Sales/interview signal** — 10–15 ICP conversations; tag objections and phrases back to clusters.

Suggested pass/fail signals (thresholds are starting hypotheses, tune with owner): a cluster moves
forward if it produces qualified-fit leads at acceptable cost OR consistent problem confirmation in
interviews; a cluster is parked if traffic is technical/free-only (C2/C10) or requires capabilities
we cannot honestly claim (C5–C8).

## 6. Constraints and non-claims

- Repo facts that limit demand capture today: no billing/subscription, static preview with
  in-memory/paste-token OIDC, no production login/session, no self-serve signup, no published
  pricing (`PROJECT.md`, `ROADMAP.md`, `deliverables/_HANDOFF.md`). Demand tests must use honest
  CTAs (waitlist, design-partner conversation) rather than fake signup or pricing.
- Do not state search volumes, competitor traffic, keyword difficulty or ranking positions without
  a dated tool export saved in the workspace.
- No analytics/tracking is configured in this batch; adding any is a separate owner-gated decision.
- `Low` confidence on every cluster until tool data or interview evidence replaces it.

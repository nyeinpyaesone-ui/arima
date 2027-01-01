# 08 — Capstone analysis: ARIMA strategy synthesis

- **Date:** 2026-12-31 · **Phase:** 1 (research) · **Status:** proposed — owner approval pending.
- **Inputs:** `research/01-market-competitors.md`, `02-keyword-demand.md`,
  `03-audience-buyer-language.md`, `04-case-studies-playbooks.md`, `05-distribution-channels.md`,
  `oss-scan.md`, `seo-strategy.md`, `10-execution-plan-grounded.md`; plus `POSITIONING.md`,
  `PROJECT.md`, `CONSTITUTION.md`, `ROADMAP.md`, `DESIGN.md`, `ACCEPTANCE.md`,
  `docs/software/architecture/module-ownership.md`, `api/openapi.yaml`.
- **Evidence rule:** repo facts are `[repo]`; public competitor/OSS facts are well-established
  general knowledge marked with confidence; **all keyword/volume/SERP claims are hypotheses**
  (web search unavailable — HTTP 402 — no keyword tool or Search Console). No fabricated metrics,
  quotes, testimonials or customer names appear anywhere in this dossier.

## 1. Ground truth (verified against the tree, 2026-12-31)

- **Product:** ARIMA ERP Operations Platform — Rust/Axum modular monolith (`arima-api`) on
  PostgreSQL with forced RLS, exact `NUMERIC` money/quantity, transactional outbox + separate
  worker binary, OpenAPI 3.1 contract (`api/openapi.yaml`, 137 paths / 189 operations, 187 of 188
  routes covered), static dependency-free `web/` preview embedded in the API and also served by a
  separate nginx container (ADR-017).
- **Target architecture (owner-approved, ADR-018):** 14 business modules (Identity, Organization,
  Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing, HR, CRM, Reporting,
  Integrations, Audit) in four layers, single Rust Core container + separate PostgreSQL + separate
  outbox worker + separate frontend container. Documented in
  `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` and `module-ownership.md`
  (88 application tables, 27 merged module routers, 39 Alembic revisions, head
  `0038_erp_crm_mfg_ext`).
- **Real maturity gaps (honest):** no payroll/leave, no tax engine, no fixed assets, no
  inventory valuation/costing, no warehouse bins/picking, no manufacturing completion/material
  consumption/QC/costing, no CRM pipeline analytics/service/quotes, no sales pricing/quotation
  engine, no identity-admin routes, reporting has 0 owned tables, browser preview uses an
  in-memory PKCE/paste-token auth and is not a production login/session lifecycle.
- **Delivery state:** Rust runtime + separate frontend container code exist; production still
  runs the Python compatibility runtime (root `Dockerfile`) until roadmap cutover gates;
  staging is Kubernetes-only and intentionally non-deployable until owner-supplied secrets;
  `.ship/state.yml` has phases 4–7 historically recorded done and phase 8 `in_progress`
  (`gate_passed: false`). Public GitHub repo has **no LICENSE** decision and empty description.

## 2. Market synthesis (from `01` + `03`)

- **Category:** SMB/light-enterprise ERP and operations platform. Incumbents: Odoo (Community +
  Enterprise), ERPNext/Frappe, Dolibarr, Tryton, Microsoft Dynamics 365 Business Central,
  QuickBooks/Xero (accounting-first), NetSuite/Zoho One (mid-market suite). Odoo Community and
  ERPNext are free and suppress willingness to pay for "another ERP" on feature count alone.
- **Real threats:** every competitor has far broader module coverage (payroll, tax, fixed assets,
  valuation, warehouse, quotes). Competitors win through partner/reseller channels ARIMA does not
  have yet. Local Myanmar payment/tax/invoicing integrations matter to local buyers and do not
  exist yet. "Rust" is unknown to SMB buyers and must be translated into business outcomes.
- **Whitespace ARIMA can honestly claim today:**
  1. One exact-decimal operational + ledger core on PostgreSQL with **forced RLS** and
     transaction-local tenant context.
  2. **API-first** `/api/v1` + idempotency + signed outbox webhooks and a published OpenAPI 3.1
     contract — strongest for implementation partners and multi-app retailers.
  3. **Modular monolith** with explicit 14-module ownership and clear boundaries — between
     Odoo/ERPNext app sprawl and microservice ERPs; credible for self-hosting/data-residency.
  4. **MMK-first exact-decimal currency context** — positioning today; becomes a differentiator
     only once localization (tax/invoicing/payments) lands.
- **Wedge choice is required from the owner.** Candidate wedges (mutually compatible, but pick the
  lead message): (a) multi-branch inventory + POS + finance for distributors/retailers; (b)
  forced-RLS multi-tenant ERP for self-host / data-residency evaluators; (c) API-first ERP for
  implementation partners/integrators; (d) audit/exact-decimal ledger integrity for finance
  controllers. Everything in the dossier should be filtered through the chosen wedge.

## 3. Audience and buyer language (from `03`)

- **ICP segments:** multi-branch distributor; multi-outlet retailer/chain; light manufacturer;
  and the implementer/engineering evaluator (CTO, integration lead, ERP consultant).
- **Economic buyer vs users:** owner/managing director or finance controller buys; purchasing,
  warehouse, sales, cashiers and accounts use daily; the implementer evaluates the contract,
  tenancy and deployability.
- **Core pains (hypotheses):** stock and ledger drift from disconnected spreadsheets/tools;
  manual re-keying across branch/store systems; no audit trail; month-end reconciliation drag;
  cash/session reconciliation in POS; BOM-to-material trace in light manufacturing; cloud/multi-
  tenant data-residency concerns; integration/API pain for partners.
- **Objections to pre-empt (from `03` §4):** "another ERP has less than Odoo/ERPNext" → lead with
  isolation/API/integrity, not feature count; "no payroll/tax" → honest limits + roadmap; "Rust /
  unknown vendor" → outcome framing + self-host + open source decision; "no migration path" → the
  pilot playbook, opening balances, reconciliation checks.
- **Disqualifiers:** buyers needing payroll/tax/fixed-assets/costing on day one; enterprise
  procurement requiring SOC 2/ISO certificates ARIMA does not hold; single-location retail with
  no accounting need.

## 4. OSS reuse verdict (from `oss-scan.md`)

**Adopt generic Rust primitives (most already in use) · build domain + tenancy invariants ·
fork nothing.** Specifically:

- **Adopt (already):** `axum`, `tokio`, `sqlx` (no ORM on top), `jsonwebtoken` (`rust_crypto`),
  `reqwest`/`rustls`, `sha2`, `tracing`.
- **Adopt (incremental):** `utoipa` or a schema validator for the OpenAPI gap (coverage script
  checks method+path only); `rust_decimal` for in-Rust money math when tax/FX/apportionment lands
  (today validated strings → `::numeric` is fine); `validator` for generic bounds only.
- **Build (keep, do not replace):** in-transaction RBAC/tenant context/forced RLS; idempotency
  claim inside the transaction; transactional outbox + leased worker + dead-letter + HS-JWT
  signing; versioned `.v1` domain-event registry with alias-only compatibility; 14-module
  ownership conventions; audit immutability; reports; the dependency-free frontend.
- **Never fork:** Odoo, ERPNext, Dolibarr, Tryton, OFBiz, OpenBoxes, OS-POS, Akaunting — wrong
  stack, wrong tenancy model, and/or GPL/AGPL/EPL/unclear license (ARIMA has no LICENSE yet).
- **Reinvention flags (avoid building):** OpenAPI schema validation/codegen, decimal arithmetic,
  JWT/HTTP/DB plumbing, a generic queue/broker, external policy engines, third-party idempotency
  crates.

## 5. Distribution and go-to-market (from `04` + `05` + `seo-strategy.md`)

- **Staged, honesty-first organic programme** (no public marketing site, no SEO claims, no ads now):
  - **S0 (now, pre-v0.2.0):** GitHub hygiene (LICENSE decision, description/topics, README
    run-locally + honest-limits block); 5–8 founder-led discovery interviews; one technical
    write-up (forced RLS + exact NUMERIC in Rust/Postgres). No public site, no ads.
  - **S1 (docs origin, after owner gates):** separate static docs/marketing origin (never index
    the preview or API origin — those stay `noindex`/`Disallow: /`); four **FIT-NOW** hub clusters:
    (C3+C4) inventory+POS+accounting across branches/warehouses; (C11) multi-tenant ERP / RLS;
    (C9) API-first/headless ERP REST API; (C13) audit / exact-decimal ledger integrity.
  - **S2 (measurement after S1 live ≥2 weeks):** Search Console/Bing verification, keyword
    hypothesis validation by cluster; only then quote any volume numbers.
- **Channels:** GitHub/OSS evaluation, technical writeups, local partner/reseller discovery
  conversations, industry groups, direct founder-led outreach, docs/SEO (later), demo hosting
  (after a production-like login decision + deployment path), and only then a community launch.
- **Anti-patterns:** posting volume/rank/customer claims without data; "another ERP" feature-grid
  comparisons; marketing deferred capabilities (payroll, tax, costing, picking); indexing the
  preview/API origin; hype lists/Show HN before a 1-command demo + license + release exist.
- **Pilot/rollout playbook (from `04`):** wave 1 = Inventory + Procurement + Sales/Fulfillment +
  Finance/GL posting (POS cash-only only if needed); master-data cleanup before import; explicit
  dated opening balances with reconciliation checks; least-privilege role matrix; backup/restore
  rehearsal; role-based training; go-live checklist (health, `/api/v1/me`, representative flow,
  worker poll) then first period close.

## 6. Recommended strategy (ONE synthesis)

1. **Positioning wedge (recommend A):** lead v0.2.0 communication with **exact-decimal
   multi-branch operations + ledger core with forced RLS and a first-class API** — i.e., segment
   multi-branch distributors/retailers and implementation partners. Keep the honest gap register
   visible; never claim deferred capabilities.
2. **Product priority (grounded in `module-ownership.md` gaps + `10-execution-plan-grounded.md`):**
   - Land the rebased **versioned `.v1` domain-event registry** (`feat/versioned-domain-events`,
     3 commits on `origin/main`) after exact-head CI verification.
   - Next code slice: **owner-module application interfaces** for cross-module writes, starting
     with **Inventory (stock movements)** and **Finance (journal posting)** as owners — callers
     pass `&mut Transaction`/owner context; add PostgreSQL integration tests for rollback and
     cross-tenant rejection.
   - Defer the Cargo workspace split until boundaries + tests justify it (ADR-018 step 3).
   - Reporting stays read-only until an operational report catalog/schema is scoped.
3. **Delivery/operations priority:**
   - Get the **separate frontend container** deployed in the Railway development project once
     the owner decides the free-plan 4-service limit (remove/repurpose the stray `ERP` service or
     change plan); verify `/healthz`, `/app/`, `/app/config.json`, proxied `/health/ready`.
   - Configure **OIDC end-to-end** (`ARIMA_OIDC_ISSUER/AUDIENCE/CLIENT_ID`, redirect URI
     `{frontend}/app/`) and a **real signed outbox webhook receiver** replacing
     `https://example.invalid/arima-outbox`.
   - Keep production on the Python runtime until roadmap cutover gates are approved; staging
     manifests remain intentionally non-deployable until owner supplies K8s secrets.
4. **Go-to-market priority (S0 only now):** repo hygiene + LICENSE decision, 5–8 discovery
   interviews, one technical write-up; defer docs site/SEO/launch to S1+ after owner gates.
5. **Ship pipeline hygiene:** complete phase-1/2 artifact checks and judge scorecards honestly;
   phase-3 (`build/tests/lint/secret_scan/envs_wired`) only from exact-head CI or authorized
   remote evidence (no local DB tests exist); phases 8–9 only from real staging/production
   evidence. Never hand-edit gate fields; use `gate_check.py --apply` when genuinely green.

## 7. Key risks and mitigations

| Risk | Mitigation |
|---|---|
| Feature-grid comparison loses to free Odoo/ERPNext | Lead with isolation/API/integrity/self-host; publish honest gap register |
| No payroll/tax/valuation/costing blocks SMB deals | Scope wave-1 pilot to what exists; roadmap those modules with owner priority |
| Overclaiming (docs/SEO/README) damages trust | Honest-limits block everywhere; no fabricated numbers/testimonials; label hypotheses |
| Auth preview is not production-ready | Production OIDC lifecycle + session before any hosted demo; fail-closed defaults |
| Deploy blocked by 4-service free-plan limit | Owner decision: remove stray service or adjust plan before frontend deploy |
| No LICENSE blocks OSS evaluation and any fork/link decision | Owner chooses license (MIT suggested in community branch) before public promotion |
| Local DB tests unavailable | Rely on GitHub-hosted exact-head qualification; never cite skipped tests as coverage |

## 8. Open questions for the owner (blocking phase-1 exit)

1. **Wedge:** which lead positioning for v0.2.0 — (A) multi-branch inventory+POS+finance,
   (B) forced-RLS multi-tenant/self-host, (C) API-first for implementers/integrators, or a
   combination with a stated primary?
2. **Code order:** approve landing the rebased `feat/versioned-domain-events` slice first, and the
   owner-module interfaces starting with Inventory + Finance?
3. **DESIGN direction:** confirm A — Ledger Desk (chosen locally 2026-12-31) and dark-mode scope
   (not shipped today).
4. **License & public surface:** which license (repo has none today)? Publish a repo description/
   topics and later a separate public docs/demo origin? Approve S0 outreach activities?
5. **Railway:** remove/repurpose the stray `ERP` service or change plan to deploy the frontend
   container in the development project?
6. **Credentials/config:** who supplies `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`,
   `ARIMA_OIDC_CLIENT_ID`, `ARIMA_OUTBOX_WEBHOOK_URL` (routable HTTPS),
   `ARIMA_OUTBOX_WEBHOOK_SECRET` (≥32 chars), and when do staging/production cutovers happen?
7. **OpenAPI generation (`oss-scan.md` Q2):** adopt `utoipa` (per-module rollout) or keep the
   hand-authored `api/openapi.yaml` plus an external schema validator?
8. **Decimal boundary policy (`oss-scan.md` Q3):** in-Rust `rust_decimal` with explicit rounding
   for new modules, or continue validated strings → PostgreSQL `::numeric` everywhere?
9. **Deeper Rust ERP landscape audit (`oss-scan.md` Q4):** whether to invest in a code-level review
   of star/recency-matched Rust ERP repos before the first public release.

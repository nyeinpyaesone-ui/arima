# 01 — Market context and competitor / prior-art teardown

- **Date:** 2026-12-31
- **Pipeline phase:** 1 (research), worktree `arima-arch-alignment`
- **Evidence basis:** repo positioning and verified architecture docs (`POSITIONING.md`, `PROJECT.md`,
  `CONSTITUTION.md`, `ROADMAP.md`, `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`,
  `docs/software/architecture/module-ownership.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`,
  `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md`), plus well-established public knowledge of
  the named products. **No live web research, pricing lookup, review scraping or market-sizing run
  was performed for this file.**
- **Confidence legend:** `High` = stable public fact unlikely to have changed; `Med` = public fact
  that may have drifted since model knowledge, verify before publishing; `Low` = directional
  judgement or hypothesis, not a fact.
- **Guardrail:** no invented metrics, customer counts, analyst scores, review quotes, URLs or
  prices. Where a number would be needed, it is marked `VERIFY` instead.

## 1. Market context (what is actually being sold)

ARIMA's target problem is operational truth across branches: procurement, stock, sales, POS and
finance kept in disconnected spreadsheets/tools, producing stock and ledger drift and manual audits
(`POSITIONING.md`). The buyers are small-to-mid-market distributors, retailers and light
manufacturers, starting in an MMK currency context, plus the implementation/engineering teams who
evaluate and run the platform.

Segments that matter (shapes, not sizes — market size is `VERIFY`/unmeasured here):

| Segment | Core need | Incumbent pattern | Confidence |
|---|---|---|---|
| Multi-branch distributor | Purchase-to-stock-to-sale trace, branch/warehouse transfers, AR/AP, stock accuracy | Spreadsheets + separate accounting package, or regional ERP | Med |
| Multi-outlet retailer / chain | POS sessions, cash/tender close, shared item master, branch replenishment, daily sales-to-ledger | Standalone POS + accounting, rarely integrated | Med |
| Light manufacturer | BOM, work orders, material issue/receipt, light costing, purchasing + inventory | Spreadsheet MRP or mid-market ERP add-on | Med |
| Implementation / engineering evaluator | Self-hostable, API-documented, tenant-isolated platform to implement or integrate | Odoo/ERPNext community + custom modules, or bespoke builds | Med |

Myanmar / MMK context (directional, `Low`–`Med`; verify locally before public claims): SMB
digitization is POS/accounting-first; mobile wallets and QR rails (KBZPay, WavePay, MMQR — `Med`)
are common while card acquiring is thinner than in neighbouring markets. MMK nominals are large
with non-trivial rounding/unit conventions, raising the cost of float/spreadsheet math — an opening
for exact-`NUMERIC` positioning, but **no Myanmar tax, e-invoicing or payroll capability exists yet**
(`ROADMAP.md`, `POSITIONING.md`). ARIMA is also pre-commercial: no billing/subscription, static
preview client, partial modules, production on the Python compatibility runtime (`PROJECT.md`), so
this teardown describes where ARIMA *intends* to compete, not current parity.

## 2. Competitor teardown

### 2.1 Odoo (Community + Enterprise)

- **Stack / licensing:** Python backend on PostgreSQL, XML/OWL JavaScript front end; Community is
  open source (LGPLv3, `High`), Enterprise is proprietary per-user subscription (`High`, price
  `VERIFY`). Large module marketplace and partner channel (`High`).
- **Strengths:** broadest integrated SMB suite (CRM, Sales, Purchase, Inventory, POS, Accounting,
  Manufacturing, HR, Website); modular app install; strong partner/implementer ecosystem; cloud or
  self-host; huge community and documentation (`High`).
- **Limitations / whitespace:** accounting localization and enterprise features often sit behind
  Enterprise licensing; module sprawl and upgrade cost; multi-branch/warehouse and tenant isolation
  are app-level/organisational rather than database-enforced per tenant; customizations can drift
  from upstream (`Med`). Odoo is single-tenant per database instance in typical deployments, so
  "multi-tenant SaaS with forced RLS" is not its model (`Med`).
- **Threat to ARIMA:** **High.** Odoo Community is free, familiar and has an existing Myanmar-adjacent
  partner/reseller pool (`Low`–`Med`). "Why not Odoo?" will be the first buyer objection.

### 2.2 ERPNext / Frappe

- **Stack / licensing:** Python (Frappe framework) with JavaScript UI, GPLv3 open source (`High`);
  typical database MariaDB (`High`; PostgreSQL support has been partial/version-dependent — `Med`,
  verify current release). Frappe Cloud offers managed hosting (`Med`).
- **Strengths:** free and open source with broad accounting, stock, buying, selling, manufacturing,
  HR, CRM, POS add-ons; good fit for cost-sensitive SMBs and self-hosting; strong for
  implementation partners; active community (`High`).
- **Limitations / whitespace:** GPL licensing can complicate proprietary distribution/embedding;
  performance and accounting depth at multi-branch scale are common critiques (`Low`–`Med`,
  verify); MariaDB-first means ARIMA's PostgreSQL + forced-RLS + exact-NUMERIC transaction model is
  a real architectural contrast; tenant isolation is site-per-tenant, not shared-schema RLS (`Med`).
- **Threat to ARIMA:** **High.** Directly occupies the "open-source SMB ERP" shelf and the
  "ERPNext vs Odoo" comparison traffic.

### 2.3 Dolibarr

- **Stack / licensing:** PHP on MySQL/MariaDB, GPLv3 (`High`). Wide module/plugin catalogue, simple
  shared-hosting deployment (`High`).
- **Strengths:** easy LAMP deployment, broad SMB modules (invoicing, stock, POS, CRM, HR, projects),
  low cost, active community (`High`).
- **Limitations / whitespace:** older UI/UX, PHP/MySQL stack, weaker multi-warehouse and manufacturing
  depth, limited API/automation and audit hardening (`Med`). Not a tenant-isolated cloud core.
- **Threat to ARIMA:** **Low–Med.** Competes on price/simplicity and "just works on cheap hosting",
  not on architecture or branch complexity.

### 2.4 Tryton

- **Stack / licensing:** Python on PostgreSQL, GPL-3.0 (`High`); modular, server + desktop/web clients
  (`High`).
- **Strengths:** PostgreSQL-native, strong accounting core, clean modular design, loyal technical
  audience; closer to ARIMA's "PostgreSQL is authoritative" instinct than most peers (`Med`).
- **Limitations / whitespace:** smaller ecosystem and partner pool, less polished modern browser UX,
  no forced-RLS multi-tenant SaaS model, limited POS/retail ecosystem (`Med`).
- **Threat to ARIMA:** **Low–Med.** Small overlap; useful prior art for modular ERP on PostgreSQL and
  a source of technical credibility comparisons.

### 2.5 Microsoft Dynamics 365 Business Central

- **Stack / licensing:** Microsoft cloud/on-prem ERP, AL language on Business Central platform,
  proprietary subscription licensing (`High`; pricing `VERIFY`). Deep Microsoft 365/Excel/Teams/Power
  Platform integration (`High`).
- **Strengths:** mid-market finance depth, partner/implementation channel, compliance and audit
  maturity, Azure hosting, strong in multi-entity/distribution/manufacturing (`High`).
- **Limitations / whitespace:** cost and partner-led implementation length are prohibitive for small
  multi-branch SMBs; customization is AL/partner-locked; cloud-first, not open-source/self-host
  friendly for this ICP (`Med`).
- **Threat to ARIMA:** **Med.** Takes the upper end of the ICP (larger distributors) and anchors
  buyer expectations for "real ERP" features ARIMA does not yet have (tax, fixed assets, payroll).

### 2.6 QuickBooks (Online / Desktop) and Xero

- **Stack / licensing:** proprietary SaaS (QuickBooks Online, Xero); QuickBooks Desktop still widely
  used in some markets (`High`). Pricing `VERIFY`.
- **Strengths:** default small-business accounting brand, accountant familiarity, bank feeds, POS/
  payments adjacency (QuickBooks POS / Payments; Intuit ecosystem), huge channel mindshare (`High`).
- **Limitations / whitespace:** weak true multi-warehouse inventory, manufacturing and procurement
  depth; POS integration is loose or region-limited; accounting-first rather than operations-first
  (`Med`). Great at the ledger, poor at connected branch operations.
- **Threat to ARIMA:** **Med–High.** Owns the "small business accounting" default and may be the
  incumbent ARIMA must integrate with or displace. No Myanmar accounting/localization presence is a
  limitation for this ICP (`Low`–`Med`).

### 2.7 Oracle NetSuite and Zoho One (Zoho Books / Inventory / CRM / POS)

- **NetSuite:** proprietary cloud ERP for mid-market/enterprise, broad finance/ERP/CRM, expensive
  and implementation-heavy (`High`; price `VERIFY`). **Threat:** Low for the MMK SMB ICP; sets the
  ceiling of feature expectations. **Whitespace:** overkill and cost for multi-branch SMBs.
- **Zoho One:** proprietary SaaS bundle with accounting (Zoho Books), inventory, CRM, POS, HR;
  aggressive SMB pricing and app breadth (`High`; price `VERIFY`). **Threat:** **Med–High** on
  price/breadth and "one vendor for everything"; **whitespace:** integration between Zoho apps can
  feel assembled, limited self-hosting/data-control story, and MMK/Myanmar localization is unclear
  (`Low`–`Med`; verify).

### 2.8 Adjacent prior art (inventory/POS-led and local)

- **SAP Business One, Sage, Dynamics GP/NAV:** mid-market/channel incumbents (`High`); Threat
  Low–Med for this ICP, they set "mature ERP" expectations.
- **Inventory/ops-first SaaS** (Cin7, Katana, Zoho Inventory, former DEAR/Extensiv): strong
  multi-channel inventory UX (`Med`) with accounting as an integration; Threat Med on inventory,
  ARIMA's wedge is one exact-decimal core spanning stock + ledger.
- **Local Myanmar accounting/POS vendors and Odoo/ERPNext resellers:** most likely in-country
  competitor (`Low`–`Med`, needs local validation); they speak Burmese, handle local payment habits
  and price in MMK.
- **Spreadsheets + messaging apps:** the true incumbent for most of the ICP (`Med`); beats feature
  lists on familiarity and price, loses on drift, audit and multi-user controls.
- **Prior art on architectural claims:** PostgreSQL RLS multi-tenancy is established in SaaS but
  uncommon in open-source SMB ERPs (typically site/database-per-tenant) — real whitespace, though
  buyers rarely buy it directly; exact decimals, immutable posting and transactional outbox are
  standard patterns, not inventions; Rust/Axum ERP is rare (`Med`), attractive to engineering
  evaluators and a support/maturity risk for owners.

## 3. Whitespace vs ARIMA target architecture

1. **One exact-decimal operational + ledger core on PostgreSQL with forced RLS** — open-source SMB
   ERPs are typically site-per-tenant; SaaS SMB tools rarely publish their isolation model.
2. **API-first OpenAPI `/api/v1` + idempotency + signed outbox webhooks** — strongest story for
   implementation partners and multi-app retailers, beyond Odoo/ERPNext's generic APIs.
3. **Modular monolith with explicit 14-module ownership + four-container topology** — between
   Odoo/ERPNext app sprawl and microservice ERPs; maintainability and self-hosting/data-residency
   credibility.
4. **MMK-first exact-decimal currency context** — mostly positioning today; needs localization
   (tax/invoicing/payment integrations) before it becomes a sellable differentiator.

## 4. Real threats and gaps ARIMA must price in

- **Maturity gap vs every competitor:** no payroll, tax engine, fixed assets, inventory valuation/
  costing, warehouse picking/bins, quotes, CRM analytics, production login/session or billing
  (`ROADMAP.md`, `module-ownership.md`). Feature-grid comparison loses today.
- **Free incumbents:** Odoo Community and ERPNext suppress willingness to pay for "another ERP";
  ARIMA needs a wedge (isolation, API, self-host, data integrity or vertical depth), not a checklist.
- **Channel and brand:** competitors win via partners/accountants/resellers. ARIMA has none yet;
  "Rust ERP" is unknown to owners and must be translated into business outcomes.
- **Local rails:** without Myanmar payment/tax/invoicing integrations, local POS/accounting vendors
  keep an edge despite weaker architecture.

## 5. Open items for later phases (do not claim yet)

- Market size, growth, share or pricing numbers — `VERIFY` with primary sources.
- Current licensing/version facts (ERPNext database support, Odoo edition boundaries, Business
  Central/NetSuite/Zoho packaging) — `VERIFY` before external publication.
- Local Myanmar competitor names/capabilities — needs local validation.
- No customer references, reviews, logos or testimonials exist; never invent or imply any.

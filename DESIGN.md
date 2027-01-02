# ARIMA — Design direction (phase 2)

Status: **proposed 2026-12-31, owner approval pending** (this file records the current shipped
baseline and three directions for the owner to choose from; it does not claim the look is approved).

## ★ Design principle — distinctive, not templated

ARIMA is an **operations control surface for multi-branch distributors, retailers and light
manufacturers** (see `POSITIONING.md`). The look must read as a trustworthy ledger/operations desk
— dense enough for repeated daily work, legible exact-decimal numbers, explicit tenant and
permission state, and never a marketing landing page or generic starter dashboard. The existing
preview already leans this way: a dark navy workspace rail, violet accent, Manrope headings with
DM Sans body, white data panels, tabular metric cards, dense tables and explicit preview /
not-connected notices. That point of view is worth keeping and sharpening rather than replacing
with a stock template.

## Current shipped baseline (fact from `web/` at 2026-12-31)

- `web/index.html`, `web/styles.css`, `web/app.js`: dependency-free HTML/CSS/JS preview served at
  `/app/` by the Rust API in local dev and by the separate nginx container in deployment.
- Layout: fixed dark sidebar (`#101b2d` family) with workspace selector ("Demo workspace —
  Myanmar · MMK") and grouped navigation (Sales & Fulfillment, POS, Inventory, Manufacturing,
  People, Procurement, Finance, Treasury, AI Agent, Customers; Management: Integrations, Reports,
  Settings). Top bar: breadcrumb, search, status actions, OIDC sign-in/sign-out.
- Visual tokens already in use: violet accent `#655ce7`, teal/green success `#22a67d`, amber
  warning `#df9b42`, light page background, white panels with subtle `#edf0f5`/`#e3e8f0` borders,
  status pills (`paid`/`pending`/`review`), 8–10px compact UI text, 14px panel radius.
- Interaction model: every view has an explicit auth/connection state ("Not connected" →
  connected), a preview notice explaining no demo figures are substituted, loading/empty/error
  states per endpoint, and mobile breakpoints at 1100/800/480px with a slide-out sidebar.
- Honest constraint: preview data is not live until an authorized token is connected; OIDC
  sign-in is hidden when issuer/client id are unset and paste-token fallback remains.

## Competitor references

- **Odoo / ERPNext** — broad module coverage but busy dashboards, mixed visual languages and
  configuration-first screens; the useful lesson is grouped navigation and per-module list/detail
  rhythm. What ARIMA should beat: clarity of tenant/permission/connection state and exact-decimal
  presentation.
- **NetSuite / Dynamics 365 Business Central** — enterprise-grade data density and ledger
  trust signals, but heavy chrome and slow-feeling forms; the lesson is compact tables, explicit
  document status, and a persistent workspace context. What ARIMA should deliberately differ on:
  a lighter, calmer visual system and an operation-first console without enterprise chrome.
- **Modern developer-tool consoles** (e.g. observability/ops tools) — strong keyboard/search
  affordance and status chips; useful for the command/search bar and explicit readiness badges.

## Directions (owner chooses one — present, not self-approved)

- **A — "Ledger Desk" (refines current baseline, recommended for v0.2.0):** high-density
  operations console with dark navy rail, violet accent, white ledger panels, tabular numerals
  and explicit state chips. Signature: a persistent **ledger status ribbon** showing workspace
  (`tenant/branch/warehouse context`), connection state and exact-decimal totals in monospace
  tabular figures. Lowest churn: keeps the shipped `web/` structure and tokens.
- **B — "Field Office":** warm paper/ink tones, serif or slab headings, thin rules, receipt-like
  document cards, purpose-built for branch/warehouse operators printing or reading documents.
  Signature: document-as-object cards with stamped status (POSTED / DRAFT / REVERSED). Higher
  design and CSS churn; good if print/inventory-floor use is the priority.
- **C — "Control Room":** dark-first dense console with teal/amber signal accents and a
  keyboard-first command layer; signature: a command/search palette and live exception queue
  (low stock, unposted documents, failed outbox deliveries). Higher churn and requires careful
  contrast/accessibility work; best if NOC-like operational monitoring is the priority.
- **Chosen:** **A** — Ledger Desk chosen per owner direction 2026-12-31, recommended for v0.2.0 browser preview. The signature ribbon and tabular numerals from this direction are adopted, and the existing preview states are preserved. Dark mode is not shipped today; if added, contrast ratios for text, chips and focus rings are preserved and never rely on color alone for status.
  with the signature ribbon and tabular numerals adopted from this direction and the existing
  preview states preserved.

## Design tokens (direction A baseline, to be confirmed by owner)

- **Type scale:** Manrope 700/800 for headings (page title 24–28px, panel title 15–17px, metric
  value 20–24px); DM Sans 400/500/600 for body and controls (11–14px); monospace/tabular numerals
  for amounts, quantities and IDs. Compact UI labels 9–10px uppercase with letter-spacing.
- **Palette:** light background `#f6f7fb`-family, white surfaces, ink `#101b2d`/`#29364c`,
  sidebar `#101b2d`; accent violet `#655ce7` (hover `#5c52d3`); success `#22a67d`/`#e9f8f2`;
  warning amber `#df9b42`/`#fff5e7`; error red `#b44d43`/`#fff4f2`; borders `#e3e8f0`/`#edf0f5`.
  Dark mode is **not** shipped today; if added, preserve contrast ratios for text, chips and
  focus rings and never rely on color alone for status.
- **Spacing / radius / density:** 4/8/12/16/24 spacing rhythm; 8–14px panel/card radius; compact
  rows (~36–44px) for operational tables; inputs 36px tall with clear focus ring
  (`#8a82ee` border + `#655ce71a` glow).
- **Motion / states:** short 150–200ms transitions for sidebar/toast; defined hover,
  focus-visible, active, disabled, loading, empty and error states for every form and table
  action; status chips pair color with text (never color-only).

## Wireframes (layout intent)

- **Home / Overview:** workspace/connection ribbon → page heading with primary action
  ("New transaction") → metric cards (tabular values, positive/negative state) → recent
  documents table → exception/alerts panel and quick actions. One module per section, no repeated
  blocks.
- **Catalog / list (Sales, Procurement, Inventory, POS, People, Customers, etc.):** connection
  strip if token missing → compact forms for create/action flows → dense sortable/filterable
  tables with explicit empty/error rows and per-row action buttons that disable while pending.
- **Detail / workflow panel:** split or stacked form/table panels with idempotent actions,
  inline validation, explicit success/error banners, and a read-only context block showing
  tenant/warehouse/document status. Mobile collapses grids to one column at ≤800px and ≤480px.

## Non-negotiables for Build

- Preserve the honest state model: never show fabricated demo figures as live data; every
  endpoint-backed view exposes loading, empty, permission/error and not-connected states.
- Primary action on the main path (recording/connecting an authorized operation) is obvious and
  functional; OIDC sign-in buttons stay hidden when not configured and paste-token fallback
  remains available.
- Use exact-decimal string handling on the client (`BigInt` comparisons in `web/app.js`) —
  never binary floating point for displayed or submitted money/quantities.
- Serve via the separate nginx container in deployment with same-origin proxy for `/api/`,
  `/health/`, `/app/config.json`; local embedded `/app/` remains for development.
- Mobile composes at ~390px without broken navigation or duplicated modules; keyboard focus
  states and labels remain accessible.
- The chosen signature move (ledger status ribbon + tabular numerals for **A**, stamped document
  cards for **B**, command palette/exception queue for **C**) must actually ship and read as
  ARIMA-specific.

## Owner sign-off

- [ ] Owner chooses direction (A / B / C) and confirms the look before broader Build work.
- [ ] Owner confirms dark-mode scope for v0.2.0 (currently light-only).
- [ ] Record sign-off with date in `.ship/state.yml` (cannot be self-approved by the agent).

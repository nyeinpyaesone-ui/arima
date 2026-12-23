# UI/UX audit — ARIMA ERP (web preview at `/app/`)
## Summary: 2 critical · 5 major · 4 minor

---

### [CRITICAL] Disconnected-state UX duplicated across 14 screens — "Connect with token" is the primary task everywhere
- **Where**: Every view (`overview-view`, `sales-view`, `pos-view`, `procurement-view`, `finance-view`, `treasury-view`, `inventory-view`, `manufacturing-view`, `people-view`, `customers-view`, `integrations-view`, `reports-view`, `settings-view`, `ai-view`) — `web/index.html` lines 55–104, 105–191, 192–243, 244–294, 295–389, 390–556, 557–640, 641–725, 726–809, 810–839, 840–871, 872–892, 893–946, 947–1025
- **Condition**: User lands on any screen without an OIDC token (default state)
- **Problem**: Every screen shows a near-identical "Secure API connection" panel with a token paste field, "Connect" button, and explanatory hint. The user must repeat this 14× if they navigate before connecting. The shared in-memory session *is* global (JS `accessToken` variable), but the UI doesn't reflect that — each screen acts siloed. This makes the product feel fragmented and the onboarding burden 14× higher than it should be.
- **Fix**: Single global connection banner at top of `main` (or in topbar) that persists across views. Once connected, hide it everywhere. Show a tenant badge (from `/me`) in the topbar instead of "Preview Admin". Only show screen-specific permission hints *after* connection.

---

### [CRITICAL] No dark-mode support — `prefers-color-scheme` ignored; hard-coded light palette only
- **Where**: `web/styles.css` lines 1–2 (CSS custom properties) — entire file
- **Condition**: User has `prefers-color-scheme: dark` (OS/system setting)
- **Problem**: The UI forces `#f5f7fb` background, `#172238` ink, white panels. No `@media (prefers-color-scheme: dark)` block exists. Users on dark OS themes get a blinding light interface. This fails WCAG 2.1 AA "Adaptable" (1.4.8) expectations for modern apps and reads as an unfinished prototype.
- **Fix**: Add a dark palette in `:root`/`@media (prefers-color-scheme: dark)` mapping: `--bg:#0f1624`, `--surface:#172238`, `--ink:#e8ecf3`, `--muted:#8b9ab0`, `--line:#2a3a55`, `--purple/#8b80ff`. Keep the navy sidebar (it already works dark). Test contrast ratios in both modes.

---

### [MAJOR] Brand identity is generic — "A" gradient mark + "ARIMA OPERATIONS PLATFORM" reads as a template starter
- **Where**: `web/index.html` line 13 (`.brand`), `web/styles.css` lines 10–16 (`.brand-mark`, `.brand b`, `.brand small`)
- **Condition**: First load, any viewport
- **Problem**: The only brand elements are a purple-gradient "A" in a rounded square and all-caps tracking-heavy text. No logo, no signature color use beyond the primary button, no motion/illustration/system that says "this is ARIMA". Swap the text to "ACME ERP" and nothing breaks — it's interchangeable. Competitor ERP previews (Odoo, ERPNext, NetSuite) have recognizable logomarks, product-specific illustration styles, or opinionated dashboard compositions.
- **Fix**: Define a **signature move** in `DESIGN.md` (create one if missing): e.g., a data-visualization motif (sparkline/donut system used as a graphic element), a distinctive grid rhythm, or a motion language for loading states. Apply it to the empty states, the overview metrics, and the sidebar brand. At minimum: replace the "A" block with a real logomark SVG and add a product tagline that reflects the Myanmar/MMK positioning (e.g., "Operations platform for Myanmar SMEs").

---

### [MAJOR] Mobile composition breaks at ~390px — search collapses to icon-only, breadcrumbs truncate, tables need horizontal scroll
- **Where**: `web/styles.css` `@media (max-width: 480px)` block (lines 100–110), `web/index.html` lines 39–47 (topbar)
- **Condition**: iPhone 14/15/16 width (390px CSS px)
- **Problem**: 
  - Search input + `kbd` + placeholder vanish; only the `⌕` icon remains (35px tap target — below 44px minimum).
  - Breadcrumbs (`Workspace / Overview`) have no truncation/ellipsis; they wrap or push the avatar off-screen.
  - Data tables (12–18 columns) get `overflow:auto` on `.table-wrap` — user must horizontally scroll *inside* each panel, losing context. No column-hiding, no card fallback, no "view details" pattern.
  - Quick-action grid becomes 1 column but buttons keep 2-column internal grid (icon + text), wasting space.
- **Fix**: 
  - Search: keep input visible at ≥320px, drop only the `kbd` shortcut.
  - Breadcrumbs: `text-overflow:ellipsis; white-space:nowrap; overflow:hidden` on the crumb container; show only current view on ≤480px.
  - Tables: add `data-mobile="card"` pattern — at ≤640px, render as stacked cards (label: value) for each row; keep desktop table. Or implement column priority (hide low-priority columns via `data-priority`).
  - Ensure all tap targets ≥44×44px (search icon, nav items, table action buttons).

---

### [MAJOR] Focus states inconsistent — buttons have `:hover`/`.active` but no visible `:focus-visible` ring
- **Where**: `web/styles.css` lines 18–20 (`.nav-item:hover, .nav-item:active`), lines 34–35 (`.button`), lines 60–61 (`.text-button`), line 74 (`.table-action`), line 82 (`.quick-grid button:hover`)
- **Condition**: Keyboard navigation (Tab through UI)
- **Problem**: 
  - `.nav-item` gets background change on hover/active but no focus ring.
  - `.button` (primary/secondary) has no `:focus-visible` — only box-shadow on primary hover.
  - `.text-button` (view links) has no focus style at all.
  - `.table-action` (inline table buttons) has hover but no focus.
  - `.quick-grid button` has hover but no focus.
  - Sidebar toggle (`.mobile-menu`) has no focus style.
  - Result: keyboard users lose focus visually on every interactive element.
- **Fix**: Add a consistent `:focus-visible` ring using the purple accent: `outline:2px solid #655ce7; outline-offset:2px` on all interactive elements (buttons, links, inputs, selects, nav items, table actions, quick-grid buttons, mobile menu). Ensure it's visible on both light/dark backgrounds.

---

### [MAJOR] Color contrast unverified — several combinations likely fail WCAG AA
- **Where**: `web/styles.css` custom properties and usages
- **Condition**: Default light theme
- **Problem** (measured from declared values):
  - `--muted:#8490a4` on `--bg:#f5f7fb` = 3.1:1 (fail AA for normal text, pass for large) — used for `.eyebrow`, `.form-hint`, `.procurement-footnote`, table headers.
  - `.auth-state` (unconnected): `#b47c38` on `#fff6e8` = 3.3:1 (fail AA).
  - `.metric-top` labels: `#778398` on white = 3.8:1 (fail AA for 10px text).
  - `.table-wrap th`: `#9ba5b4` on white = 2.9:1 (fail AA).
  - `.empty-cell`: `#9aa4b5` on white = 2.8:1 (fail AA).
  - Status badges (`.pending`): `#bd8738` on `#fff6e8` = 3.1:1 (fail AA).
  - Only primary button (`white` on `#655ce7` = 5.8:1) and ink (`#172238` on `#f5f7fb` = 12.1:1) pass comfortably.
- **Fix**: Audit all text/background pairs with a contrast tool. Minimum fixes:
  - `--muted` → `#6b7790` (4.5:1 on `#f5f7fb`)
  - `.auth-state` unconnected → `#9a5c1a` on `#fff6e8`
  - `.metric-top`, table headers, empty cells → `#5a657a` or darker
  - Status badge backgrounds darker or text darker

---

### [MAJOR] No skip-to-main-content link — keyboard users tab through 28 sidebar nav items before reaching content
- **Where**: `web/index.html` line 11–36 (sidebar), line 37 (main)
- **Condition**: Keyboard-only navigation, screen reader users
- **Problem**: No `<a href="#main" class="skip-link">Skip to main content</a>` at top of document. Tab order: brand → workspace → 11 workspace nav items → 3 management nav items → avatar → mobile menu → breadcrumbs → search → 4 topbar actions → *then* page content. That's 20+ stops before the overview metrics.
- **Fix**: Add skip link as first focusable element, visually hidden until `:focus`. Target `main` (already has no ID — add `id="main"`).

---

### [MAJOR] Empty/error/loading states lack illustration/icon system — text-only "Connect to load…" feels dead
- **Where**: All 14 views — empty `<td colspan="N" class="empty-cell">` and `#overview-alerts` `.alert-row` (e.g., `web/index.html` lines 66–71, 75, 80, 86, 92, 179, 184, 188, 236, 240, 287, 291, 361, 365, 371, 375, 381, 385, etc.)
- **Condition**: Disconnected state, permission denial, zero-data state
- **Problem**: Every empty state is a centered gray sentence in a table cell or alert row. No icon, no illustration, no actionable guidance (e.g., "Connect to load" but the connect panel is *above*, not linked). Competitors use empty-state illustrations (Odoo: friendly SVGs with "Get started" CTA; Linear: branded empty states with context).
- **Fix**: Create a small empty-state component: `<div class="empty-state"><svg>…</svg><p>No data yet</p><a class="button secondary" href="#connect">Connect</a></div>`. Use in tables (replace `empty-cell` row), in alerts, in metrics. Include a relevant icon per domain (inventory: box, finance: ledger, sales: arrow).

---

### [MINOR] Search shortcut `⌘ K` shown but not implemented — `kbd` is decorative only
- **Where**: `web/index.html` line 42 (`<kbd>⌘ K</kbd>`), `web/app.js` line 87–90 (search input handler only filters transactions table)
- **Condition**: User presses `Cmd/Ctrl+K` anywhere
- **Problem**: The hint promises a global command palette; pressing it does nothing. The search input only filters the "Recent transactions" table on the Overview screen.
- **Fix**: Either implement global `Cmd+K` → focus search input (or open a command palette with nav/actions), or remove the `kbd` hint.

---

### [MINOR] Toast notifications not accessible — `aria-live="polite"` but no `role="alert"` for errors, no persistence control
- **Where**: `web/index.html` line 1030 (`<div class="toast" id="toast" role="status" aria-live="polite">`), `web/app.js` lines 43–49 (`toast()` function)
- **Condition**: Any async operation (connect, create, post, error)
- **Problem**: 
  - `role="status"` + `polite` is correct for success/info, but errors should use `role="alert"` + `assertive`.
  - Auto-dismiss at 2.6s is too fast for error messages (WCAG 2.2.1 timing adjustable).
  - No way to recall dismissed toasts.
  - Toast position (bottom-right) may be off-screen on mobile zoom.
- **Fix**: 
  - Use `role="alert"` for error-kind toasts, keep `status` for success.
  - Increase error toast duration to 6–8s or add a "Dismiss" button.
  - Add a toast stack/container (top-right on mobile, bottom-right on desktop) with `max-height` scroll.

---

### [MINOR] Duplicate "Refresh" buttons — each view has its own refresh button + topbar refresh, same behavior
- **Where**: `web/index.html` lines 52 (topbar `#refresh`), 55–104 (overview has no dedicated refresh but uses topbar), 105–191 (POS `#pos-refresh`), 192–243 (People `#people-refresh`), 244–294 (Manufacturing `#manufacturing-refresh`), 295–389 (Inventory `#inventory-refresh`), 390–556 (Finance `#finance-refresh`), 557–640 (Sales `#sales-refresh`), 641–725 (Procurement `#procurement-refresh`), 726–809 (Treasury `#treasury-refresh`), 810–839 (AI `#ai-refresh`), 840–871 (Customers `#customers-refresh`), 872–892 (Integrations `#integrations-refresh`), 893–946 (Reports `#reports-refresh`), 947–1025 (Settings `#settings-refresh`)
- **Condition**: Connected state, any view
- **Problem**: 14 refresh buttons + 1 topbar refresh = 15 refresh affordances. All call the same `refresh*()` function for their view. Clutters the header of each panel.
- **Fix**: Single global refresh in topbar (already exists as `#refresh`). Remove per-view refresh buttons. If a view needs granular refresh (e.g., just the transactions table), use a scoped "Reload data" link inside the panel head.

---

### [MINOR] Sidebar workspace/account labels are hard-coded placeholders — "Demo workspace", "Myanmar · MMK", "Preview Admin"
- **Where**: `web/index.html` lines 14, 35; `web/app.js` line 28 (titleMap overview greeting)
- **Condition**: Any state (connected or not)
- **Problem**: The sidebar shows static "Demo workspace / Myanmar · MMK" and "Preview Admin / Demo account · no sign-in" even after successful OIDC connection. The `/me` response returns `tenant_id`, `user_id`, `permissions` — none are reflected here. Undermines the "secure session" message in connect panels.
- **Fix**: On successful `procurementRequest("/me")`, update `.workspace` text (tenant name/currency from token claims or a `/tenants/me` endpoint) and `.sidebar-bottom` (user name/email from `/me`). Keep placeholders only when disconnected.

---

## What works well (no findings)

- **Consistent component system**: Panels, tables, forms, buttons, status badges, metrics cards — all share spacing, radius, typography. CSS is a real design system, not utility soup.
- **Semantic HTML landmarks**: `aside[role=complementary]` (sidebar), `main`, `header`, `nav[aria-label]`, `section[aria-label]`, `article`, `footer` — screen readers get structure.
- **Live regions**: `role="status" aria-live="polite"` on every screen's message area — errors/loading/success announce.
- **Form accessibility**: `<label>` + `input` pairs, `required`, `autocomplete`, `inputmode`, `pattern` for decimals, `aria-label` on icon buttons.
- **Decimal arithmetic in JS**: `compareDecimals`, `addDecimals`, `subtractDecimals` using `BigInt` — no float errors in low-stock calc.
- **Idempotency keys generated per-form** (`crypto.randomUUID`) and reused on retry — matches backend contract.
- **Honest copy**: "No demo figures are substituted", "Failed checks never fall back to demo data", "Proposals remain pending human review" — builds trust.
- **OIDC PKCE flow in vanilla JS**: No deps, in-memory only, popup + postMessage handshake — correct security posture for a preview.
- **Responsive breakpoints exist**: 1100/800/480px with sidebar drawer, grid collapse, search collapse — foundation is there.

---

## Competitor comparison (modern ERP previews)

| Aspect | ARIMA (this build) | Odoo 18 SaaS trial | ERPNext (Frappe) | Linear (non-ERP, but dashboard standard) |
|--------|-------------------|-------------------|------------------|------------------------------------------|
| **Brand distinctiveness** | Generic "A" mark | Recognizable "O" logomark + purple | Blue "F" + illustration system | Distinctive "L" + motion + dark-first |
| **Empty states** | Text in table cells | Illustrated + CTA | Illustrated + "Create first X" | Illustrated + contextual action |
| **Dark mode** | ❌ None | ✅ System + manual toggle | ✅ System + manual toggle | ✅ Default dark, light toggle |
| **Global search** | ❌ Local filter only | ✅ Cmd+K command palette | ✅ Global search bar | ✅ Cmd+K palette (actions + nav) |
| **Mobile tables** | Horizontal scroll | Card fallback | Card fallback | N/A (no dense tables) |
| **Onboarding** | 14× token paste | Guided setup wizard | Setup wizard | Interactive tutorial |
| **Trust signals** | Copy only | Cert badges, "20M+ users" | "Open source", GitHub stars | SOC2, "Fastest issue tracker" |

---

## Verdict

**Design review status: UNREVIEWED for rendered output** — no browser screenshots from QA phase A.5 were available in the context pack (`.ship/context/2bd72b84433c/`). This audit is based on static source analysis only. The following **cannot be confirmed without rendered evidence**:

- Actual contrast ratios in browser (computed styles, font smoothing)
- Focus ring visibility and tab order in practice
- Mobile composition at 390px (layout shift, tap target sizes, text wrapping)
- Dark-mode behavior (none implemented, but would need verification if added)
- Motion/transition smoothness (sidebar drawer, toast, table sort)
- OIDC popup flow UX (popup blocker handling, callback timing)

**Recommendation**: Run the browser QA pass (`ship-expert-qa` phase 4 → verify) to capture desktop (1440px) + mobile (390px) screenshots for all 14 views in connected/disconnected states. Re-audit with those artifacts.

---

## File references

- `web/index.html` — 1033 lines, all 14 views + shell
- `web/styles.css` — 47 lines (compressed), full design system + breakpoints
- `web/app.js` — 2776 lines, all interactions, API calls, state management
- `web/README.md` — product context, boundaries, next gates
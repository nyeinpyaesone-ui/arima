# arima — Design direction (UI projects)

Fill this in **Spec (phase 2)** and get the owner's sign-off on the *look* **before** Build
generates all the pages. Goal: a current, credible product — not a doc/prototype.

## ★ Design principle — distinctive, not templated (the north star)
Aim for a design that could **only belong to this product** — an identity that expresses **this
project's idea and positioning** (see `POSITIONING.md`), memorable and opinionated, while staying
**professional and usable**. Deliberately avoid the default "starter-kit / AI-generated" look: one
stock blue on white, a centered hero, three generic feature cards, an untouched component-library
theme. Pick a real point of view — a signature (type pairing, color story, layout rhythm, motion,
or illustrative/graphic device) that a user would recognize.
**Uniqueness serves the idea; it is never novelty for its own sake** — it must not cost clarity,
accessibility, or the core promise. Professional ≠ interchangeable.

## Competitor references
- **Odoo** — comprehensive module system, but cluttered UI and heavy JS framework — signature: **modular dashboard with clean data density**
- **ERPNext** — open source, Frappe framework, good coverage — signature: **form-heavy with desk metaphor**
- **NetSuite** — enterprise, SuiteScript customization — signature: **record-centric with sublists**
- **What everyone does the same:** left nav + top bar + card grid dashboard + modal forms
- **Choose to differ on:** **terminal-inspired density** — monospace tables, keyboard-first navigation, command palette primary, minimal chrome

## Direction (pick ONE — present 2–3 genuinely DIFFERENT directions, owner chooses)
> Not three shades of the same template — three distinct points of view. For each, name the ONE
> signature move that makes it *this* product's own.
- **A — "Terminal Ledger":** Monospace-first, high information density, keyboard-driven — signature: **command palette (⌘K) as primary navigation, no modals for CRUD, inline editing in tables**.
- **B — "Clean Sheet":** Generous whitespace, proportional type, progressive disclosure — signature: **single-column focused views with context panels that slide, not pop**.
- **C — "Operational Canvas":** Spatial layout with draggable panels, visual workflow mapping — signature: **canvas-based process view (AR/AP flow as swimlanes), not list views**.
> ⛔ **Chosen:** A — owner approved on 2026-12-23.

## Design tokens (the chosen direction)
- **Type scale:** `JetBrains Mono` / `12–13–14–16–20–28px` — monospace for data, proportional for UI chrome
- **Palette:** Dark default (`#0d1117` bg, `#161b22` surface, `#e6edf3` text, `#58a6ff` accent, `#f78166` danger); light variant available
- **Spacing / radius / density:** 4px base unit, 0px radius (sharp), compact tables (8px row height)
- **Motion / states:** 150ms ease-out for panel slides, focus-visible ring (2px accent), loading skeleton for async data, empty state with action hint

## Wireframes (rough is fine — layout intent)
- **Home:** Command palette center (⌘K), recent entities sidebar, key metrics bar top — no hero, no duplicate modules
- **Catalog / list:** Full-width monospace table, inline filters in header row, ⌘K opens command palette for actions
- **Detail:** Two-pane — left: entity header + tabs (General, History, Audit, Relations); right: context panel (related entities, quick actions)

## Non-negotiables for Build
- The chosen direction's **signature move actually ships** — the built pages read as *this* product,
  distinctive and on-idea, not a swapped-logo generic template.
- Primary CTA is obvious and does the promised action (see `ACCEPTANCE.md` core promise).
- Mobile composes at ~390px (header/hero don't break); no module shown twice.
- Brand identity beyond a text string (mark/logo, consistent voice).
- Accessibility: WCAG 2.1 AA — focus management, color contrast, semantic HTML, ARIA for command palette.
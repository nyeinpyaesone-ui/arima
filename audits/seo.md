# SEO audit — ARIMA Operations Platform (2026-12-24)

> Historical audit snapshot — retained for traceability only. Per AGENTS.md, it does not override current source documents and does not qualify any commit newer than the HEAD cited inside.

## Summary: 0 critical · 3 major · 5 minor (+3 summarized minors)

**Project type note:** ARIMA is an internal B2B ERP / operations platform, not a public content or marketing site. The `web/` preview is a single-page vanilla HTML/CSS/JS app embedded via `include_str!` and served at `/app/`. There is no live server to crawl; this audit is a static file review only. Traditional SEO (search ranking, organic traffic) is lower priority here than API discoverability (OpenAPI), internal navigation, and preventing accidental public indexing of internal business UI.

---

## Findings

### [MAJOR] No `<meta name="description">` on the preview page
- Where: `web/index.html:7`
- Problem: The `<head>` defines `<title>ARIMA — Enterprise Operations</title>` but has no `<meta name="description">`. Search results, social previews, and browser tabs have no controlled description of what the app does.
- Impact: No meaningful snippet in search/social results; the page relies on auto-generated or empty descriptions, reducing clarity if the URL is ever shared or indexed.
- Fix: Add a meta description, e.g.:
  `<meta name="description" content="ARIMA ERP Operations Platform — tenant-scoped procurement, inventory, sales, finance, and treasury workflows. Browser preview served at /app/.">`

### [MAJOR] No `robots` meta tag — internal app could be indexed if exposed publicly
- Where: `web/index.html:4-8` (the `<head>` section)
- Problem: No `<meta name="robots">` directive is present. If this internal ERP is exposed on a public host (staging, demo, reviewer environment), search engines can index tenant-facing screens, forms, and UI structure.
- Impact: Accidental public indexing of an internal application, potentially exposing business UI, form fields, and navigation structure to search engines.
- Fix: Add `<meta name="robots" content="noindex,nofollow">` to the preview `<head>`. Remove only if the application is intentionally made public.

### [MAJOR] Document `<title>` never updated by SPA navigation
- Where: `web/index.html:7` + `web/app.js:51-53`
- Problem: The `<title>` element is static ("ARIMA — Enterprise Operations"). The `navigate()` function in `app.js` updates the visible `#page-title` `<h1>` and breadcrumb text (line 52) but never writes to `document.title`. Every view (Overview, POS, Finance, Inventory, etc.) shares the identical document title.
- Impact: Poor accessibility (screen readers announce the wrong title), poor browser-tab/bookmark identification, and SEO dilution — all views look identical in search results and history if the page is ever indexed.
- Fix: In `navigate()` (app.js), update the document title to match the active view, e.g. `document.title = copy[0] + ' — ARIMA ERP';`.

### [MINOR] No Open Graph or Twitter Card tags
- Where: `web/index.html:4-8`
- Problem: No `og:title`, `og:description`, `og:image`, `og:type`, `og:url` or `twitter:card`/`twitter:title`/`twitter:description` metadata. Links shared in chat, email, or social will show a bare URL or auto-extracted content.
- Impact: Poor link-preview quality when the preview URL is shared internally.
- Fix: Add minimal OG + Twitter Card meta tags in `<head>` (title, description, type=website, url, and an image if available).

### [MINOR] No structured data (JSON-LD)
- Where: `web/index.html` (entire file — no `<script type="application/ld+json">`)
- Problem: No schema.org structured data block (Organization, WebSite, etc.).
- Impact: Search engines and AI/LLM crawlers receive no machine-readable entity information about the application or organization.
- Fix: Add JSON-LD for Organization (and optionally WebSite) with name, url, description, and logo if available.

### [MINOR] No favicon declared
- Where: `web/index.html` (no `<link rel="icon">`)
- Problem: No favicon is declared in `<head>`. Browsers will request `/favicon.ico` by default and receive a 404.
- Impact: Minor; 404 noise in access logs, no tab/bookmark icon.
- Fix: Add `<link rel="icon" href="/app/favicon.ico">` (or the correct served path) and provide the icon file.

### [MINOR] No `robots.txt`, `sitemap.xml`, or `llms.txt`
- Where: Project root — none found (globs `**/robots*`, `**/sitemap*`, `**/llms*` returned no files)
- Problem: No `robots.txt` to guide crawlers, no `sitemap.xml` for URL discovery, and no `llms.txt` for AI/LLM crawlers.
- Impact: No crawl guidance for search engines; AI crawlers cannot discover site structure via llms.txt.
- Fix: Add `robots.txt` (disallow internal/private paths if ever public), `sitemap.xml` (if the app is made public), and consider `llms.txt` for AI discoverability.

### [MINOR] Multiple `<h1>` elements in raw HTML (single URL, SPA context)
- Where: `web/index.html:51,107,194,246,297,392,559,643,728,812,842,874,895,949` — 14 `<h1>` elements across all view sections
- Problem: Every view section has its own `<h1>`. Only one is visible at a time (others carry the `hidden` attribute), but the raw HTML document contains 14 h1s on a single URL.
- Impact: Minor heading-outline concern. Acceptable for an SPA where `hidden` controls visual visibility, but not ideal for a strict document outline.
- Fix: Accept as-is (SPA with `hidden` visibility management), or demote non-active view headings to `<h2>` for a stricter outline.

---

## Additional minors (summarized, not individually listed)

### [MINOR] Generic operationId values in OpenAPI spec
- Where: `api/openapi.yaml:128` (`operationId: get` for `GET /`), and several other endpoints use verbose pattern-based names
- Problem: Some operationIds are not descriptive (e.g., plain `get`), complicating client SDK generation and API documentation navigation.
- Impact: Reduced API discoverability and developer experience.
- Fix: Rename generic operationIds to descriptive names (e.g., `getRoot`, `getHealthLive`, `getHealthReady`).

### [MINOR] OpenAPI `info` block missing `contact` and `externalDocs`
- Where: `api/openapi.yaml:3-11`
- Problem: The `info` object has title, version, description, and license but no `contact` (email/URL) and no `externalDocs` link.
- Impact: API consumers cannot find support contact or supplementary documentation from the spec.
- Fix: Add `contact` and `externalDocs` to the `info` block.

### [MINOR] Contract-only paths not marked `deprecated`
- Where: `api/openapi.yaml:79-104` (`/api/v1/accounts` GET/POST marked `x-arima-status: contract-only`, not implemented or routed by the Rust API)
- Problem: Paths marked as contract-only placeholders are not flagged `deprecated: true` in OpenAPI, so clients may attempt to call unimplemented endpoints.
- Impact: Developers may try to use endpoints that return 404 or are not routed.
- Fix: Add `deprecated: true` and clarify in the description that these paths are not routed by the Rust API; use the implemented alternatives (e.g., `/api/v1/accounting/accounts`).

---

## Items verified as present / not flagged

- **Viewport meta**: Present — `<meta name="viewport" content="width=device-width, initial-scale=1">` (`web/index.html:5`)
- **Theme color**: Present — `<meta name="theme-color" content="#101b2d">` (`web/index.html:6`)
- **Language**: Present — `<html lang="en">` (`web/index.html:2`)
- **Charset**: Present — `<meta charset="utf-8">` (`web/index.html:4`)
- **Semantic HTML**: Good — `<main>`, `<nav>`, `<aside>`, `<section>`, `<article>`, `<footer>`, `<header>` used appropriately (`web/index.html:11-1029`)
- **ARIA labels**: Present on navs, search, buttons, status regions (`web/index.html:13,16,30,42,45,65,...`)
- **Breadcrumbs**: Present in topbar (`web/index.html:40`)
- **Internal linking**: Sidebar navigation with `data-view` attributes and `[data-view-link]` buttons (`web/index.html:13-34`, `web/app.js:82-83`)
- **Mobile responsive**: CSS media queries at 1100px, 800px, 480px (`web/styles.css:1,31,32`)
- **`<title>` tag**: Present but static (see MAJOR finding #3)
- **OpenAPI spec**: Present at `api/openapi.yaml` (3.1.0), with servers, security scheme, operation summaries
- **README.md**: Well-structured developer/orientation doc at repo root; no SEO issues (developer-facing audience)

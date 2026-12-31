# SEO / go-to-market strategy — ARIMA ERP Operations Platform

- **Date:** 2026-12-31 · **Phase:** 1 (research) · **Worktree:** `/home/devuser/workspace/arima-arch-alignment`
- **Sibling research reused (not re-derived):** `research/01-market-competitors.md`, `02-keyword-demand.md`,
  `03-audience-buyer-language.md`, `04-case-studies-playbooks.md`, `05-distribution-channels.md`.
- **Evidence basis:** those files plus `POSITIONING.md`, `PROJECT.md`, `CONSTITUTION.md`, `ROADMAP.md`,
  `README.md`, `DESIGN.md`, `audits/seo.md`, `docs/README.md`, `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`,
  `.ship/state.yml`, `rust-api/src/main.rs`, `web/index.html`, `api/openapi.yaml`.
- **Status:** **every keyword, volume, difficulty, ranking and SERP claim below is a HYPOTHESIS.**
  Web search is unavailable in this environment (HTTP 402 billing error, 2026-12-31) and no keyword tool or
  Search Console property was queried. No number in this file may be pasted into external copy.
- **Confidence tags:** `[repo]` verified in repo · `[pattern]` established public practice · `[inference]` our
  reasoning, unvalidated · `Low` unless a tool export or interview replaces it.

## 0. Ground truth — what is indexable today (facts)

| Fact | Evidence |
|---|---|
| The only web surfaces are `/`, `/robots.txt`, `/health/*`, `/metrics`, `/app/*` (API + preview). No marketing site, no docs site, no public signup. | `PROJECT.md` §7, §8 `[repo]` |
| `robots.txt` disallows every crawler (`User-Agent: * / Disallow: /`) — the whole API origin is intentionally unindexed. | `rust-api/src/main.rs:132-137` `[repo]` |
| Preview HTML is `noindex,nofollow`; title/description/favicon present. **No** Open Graph/Twitter tags, **no** JSON-LD, **no** sitemap.xml, **no** canonical, **no** llms.txt (grep 2026-12-31). | `web/index.html:7-10`, grep, `audits/seo.md` `[repo]` |
| No analytics/tracking configured anywhere. | research/02 §6; `deliverables/_HANDOFF.md` gated item 3 `[repo]` |
| No billing, pricing, subscription or self-serve signup. Preview needs a pasted/in-memory OIDC token. | `PROJECT.md` §8; `README.md` §Current experience `[repo]` |
| Production runs the Python compatibility runtime; Rust cutover and staging → production are gate-blocked. `.ship/state.yml`: phase 8 (deploy) `in_progress`, `gate_passed: false`. | `POSITIONING.md`, `ROADMAP.md`, `.ship/state.yml` `[repo]` |
| Public GitHub repo exists with **no LICENSE** decision recorded (re-verify). Frontend container deploy blocked by free-plan service limit. | research/05 §1 (live `gh repo view` 2026-12-31); `ROADMAP.md` P0 `[repo]` |
| The app shell must never become a marketing landing page. | `DESIGN.md:11` `[repo]` |

**Consequence `[inference]`:** the correct posture is a **deliberately staged, honesty-first organic programme**:
keep the preview and API origin non-indexable, keep the product restriction (`DESIGN.md`), and build a
*separate* public docs/marketing surface only after the owner decisions in §9. Organic search is a
month-6+ channel for ARIMA, while GitHub, docs and direct/design-partner outreach own the next 90 days.

## 1. Demand & keywords (buyer-fit filtered)

Hypotheses inherited verbatim in intent from `research/02-keyword-demand.md` (clusters C1–C14, buyer-fit filter §4).
What this file adds is the **search-moment shape** and the **content artifact** each cluster would need.

| Cluster (`research/02` id) | Search-moment (hypothesis) | Intent | Fit | Evidence we could honestly publish | Confidence |
|---|---|---|---|---|---|
| C3+C4 Inventory+POS+accounting across branches/warehouses | "inventory and POS software with accounting" · "multi branch inventory management" | Commercial | **FIT-NOW** | Module map, exact-`NUMERIC` core, honest gap list, preview walkthrough | Low |
| C11 Multi-tenant ERP / RLS | "ERP with row level security" · "multi tenant inventory system" | Technical eval | **FIT-NOW** | Forced-RLS + transaction-local tenant context + audit `docs/software/architecture/rls-audit.md` | Low |
| C9 API-first / headless | "ERP REST API" · "inventory API for developers" | Developer eval | **FIT-NOW** | `api/openapi.yaml` 3.1 (187 ops / 188 routes per `ROADMAP.md`), idempotency, signed webhooks | Low |
| C13 Audit / exact-decimal ledger integrity | "inventory accounting reconciliation" · "ERP with audit trail" | Problem-aware | **FIT-NOW** | Same-transaction audit + idempotency, immutable posted docs, reverse-not-edit | Low |
| C2 Self-hosted / open source ERP | "self hosted ERP" · "open source ERP with inventory and accounting" | DIY/technical | **FIT-LATER** (needs LICENSE + messaging) | Four-container topology, Compose quickstart | Low |
| C10 Rust/Axum ERP | "Rust ERP" · "ERP written in Rust" | Developer curiosity | **LOW-PRIORITY** (tiny, high signal) | ADR-018 architecture, qualification-CI story | Low |
| C12 Migration / replacement | "Excel to ERP inventory" · "Odoo alternative for multiple branches" | Commercial comparison | **FIT-LATER** (no migration tooling) | Evaluation checklist only — **no "vs" claims** without verified facts | Low |
| C5 Distributor ERP · C6 Light manufacturing | "ERP for distributors" · "small manufacturer ERP with BOM" | Vertical commercial | **FIT-LATER** (partial procurement/BOM; no costing/completion) | Waitlist / playbook content only | Low |
| C7 English-Myanmar queries (ERP/POS/accounting Myanmar) | local commercial | Local commercial | **FIT-LATER** (no tax engine/payroll/MMK localization) | Do not run ads or claims; hold | Low |
| C8 Burmese-language queries | local commercial | Local commercial | **FIT-LATER** — needs native research, **no invented stems** | Nothing yet | Low |
| C1 Generic SMB ERP · C14 POS hardware ops | broad/high competition | — | **DO-NOT-TARGET** | — | Low |

**Buyer-fit filter applied before counting anything as demand** (`research/02` §4): multi-branch/multi-warehouse
shape · ≥2 of procurement/inventory/sales/POS/finance · open to self-host/API/partner-led · MMK or pilot-willing
· no payroll/tax/fixed-assets/costing as a day-one blocker. Traffic from free-only, single-till or
statutory-tax-first searchers is **vanity traffic — do not build pages for it**.

**Validation gates (no live data now `[repo]`):** Keyword Planner/Bing Webmaster regional bands for the FIT-NOW
clusters once a public property exists; Search Console queries after launch; 10–15 ICP interviews (`research/03`
§7). Until then every cluster is `Low` confidence and no volume is quoted.

## 2. Competitor SERP landscape + whitespace

No SERP was fetched (tool unavailable). The landscape below is the teardown from `research/01` restated as
**what ranking content looks like** by cluster — `[pattern]`, verify with a live SERP check before targeting.

| Query shelf | Who typically occupies it | Content shape typical of page 1 | Whitespace ARIMA can own honestly | Threat |
|---|---|---|---|---|
| "open source ERP" / "Odoo alternative" / "ERPNext vs Odoo" | Odoo, ERPNext/Frappe, comparison/affiliate sites, listicles | Feature grids, pricing tables, migration guides, affiliate reviews | **Forced-RLS multi-tenant isolation**, exact `NUMERIC`, OpenAPI + outbox, four-container topology — published as architecture docs, not a checklist fight | **High** — free incumbents suppress willingness to pay (`research/01` §2.1/2.2) |
| "ERP for multi-branch / multi-warehouse" | Mid-market SaaS, vertical vendors, agencies | Vertical landing pages, demo CTAs, "features" pages | An **evaluation checklist** + honest gap register from a repo that actually implements transfers/reservations across warehouses | Med |
| "ERP REST API" / "headless ERP" | Vendor API docs, dev blogs, integration marketplaces | Reference docs, SDK pages, quickstarts | A public OpenAPI 3.1 contract + idempotency + signed webhook contract (rare in SMB ERP) | Low–Med |
| "ERP with audit trail / exact decimal" | Accounting vendors, compliance vendors | SEO explainers, compliance gst-tax content | Same-transaction audit/idempotency design write-up; immutable posted documents | Low |
| "Rust ERP" / "Axum ERP" | Hobby repos, listicles, HN threads | GitHub repos, blog posts, Show HN | The only 14-module Rust/Axum modular monolith with qualification CI — **developer audience, not buyers** | Low (signal, not sales) |
| Myanmar/POS/accounting local queries (C7/C8) | Local vendors, resellers, Facebook pages | Localized features, pricing in MMK, Burmese copy | **None today** — no tax/payroll/payment rail integration (`ROADMAP.md`) | Med–High locally |

**Real threats `[pattern]`/`[inference]`:** (1) free Odoo Community / ERPNext — the first buyer objection
(`research/03` §4); (2) **AI answer engines**, which summarise "best open-source ERP" without sending clicks —
answered by §4 AEO, not by more listicles; (3) local Myanmar vendors who speak Burmese and handle local
payment habits; (4) the true incumbent, **spreadsheets + chat** (`research/01` §2.8).

## 3. Audience & channels

Audience split from `research/03` §1 + `research/05` §2. ARIMA is a **developer-evaluable project, not a
frictionless product** today (`[repo]` `ROADMAP.md`).

| Audience | What they search / where they are | Channel that actually works (pattern) | Anti-pattern to avoid |
|---|---|---|---|
| Implementers / engineering evaluators (CTO, ERP consultant, integrator) | "ERP REST API", "multi tenant ERP", "Rust ERP" — GitHub topics, OpenAPI docs, HN/dev.to | Technical write-ups canonical-linked from a docs site; GitHub README + release notes; `good first issue` backlog | Posting bare links into HN/Reddit; multi-posting the same write-up |
| Owner / finance controller of a multi-branch distributor | "multi branch inventory software", "POS with accounting" — search + peers + accounting firms | Problem-first docs/guide pages, evaluation checklist, design-partner conversations | Fake testimonials/logos/customer counts (CONSTITUTION hard rule) |
| Multi-outlet retailer operator | "point of sale with inventory", "POS cash reconciliation" | Playbook pages (opening balances, role matrix); local partner intros | Claiming card/mobile-wallet settlement (POS has cash-only manual acceptance) |
| Local Myanmar implementers / accounting-IT firms | relationship networks, Facebook/industry groups, events | Direct outreach + partner discovery (`research/05` §3.3/3.4) — Low confidence, needs local validation | Scraped mass email/WhatsApp/Telegram blasts; auto-translated Burmese copy |
| OSS browser (secondary) | GitHub, self-hosting, Postgres/Rust communities | One honest Show HN only when demo + LICENSE + release exist | Bought stars, vote rings, "please star" DMs |

**Anti-ban / platform rules `[pattern]`:** disclose maintainer status, one self-post per community, follow each
community's self-promotion rules, no engagement automation, no astroturf reviews, synthetic demo data only
(`research/05` §4).

## 4. Content / programmatic-SEO plan

### 4.1 Technical readiness checklist (do-first, cheap — `[repo]`-grounded)

| # | Item | Where | Now / Later | Why |
|---|---|---|---|---|
| T1 | **Keep** the app origin non-indexable (`Disallow: /` + `noindex,nofollow`) and make the public marketing/docs site a **separate origin** with its own permissive robots. | `rust-api/src/main.rs:132-137`, `web/index.html:9` | **Now (do-not-change rule)** | `DESIGN.md:11` product restriction + token-bearing preview must never be indexed (`audits/seo.md` MAJOR #2) |
| T2 | Add `sitemap.xml`, `robots.txt` (permissive + sitemap pointer), `llms.txt` on the **docs/marketing origin** only. | new site | Later (needs site) | `audits/seo.md` MINOR #5 is still open for a public site |
| T3 | Add Open Graph/Twitter tags + JSON-LD (`Organization`, `WebSite`, `SoftwareApplication`, `BreadcrumbList`) + canonical URL on marketing pages. | new site | Later | `audits/seo.md` MINOR #4/#5; share previews & entity clarity |
| T4 | Server-rendered (or static-generated) marketing/docs pages — **not** an SPA shell; one URL per question, one `<h1>` each. | new site | Later | The `web/` preview's SPA/14-h1 shape (`audits/seo.md` MINOR #8) is unsuitable for ranking |
| T5 | Public, crawlable docs: `docs/README.md` structure (concepts, architecture, API, user guide) with per-page descriptions and stable slugs; keep roadmap/limits pages current. | docs tree → site | Later | Strongest existing raw material (`research/05` §3.6) |
| T6 | Versioned, indexable API reference generated from `api/openapi.yaml` (3.1); fix generic `operationId`s (`audits/seo.md` minors). | `api/openapi.yaml` | Later (cheap parser) | Captures C9 developer queries |
| T7 | Search Console + Bing Webmaster verified; analytics choice decided (owner-gated — `deliverables/_HANDOFF.md` item 3). | owner | Later | Measurement requires it (§7) |

### 4.2 Topic clusters → query-named pages (all honest to current repo facts)

| Cluster | Proposed page (title = the question) | Primary source |
|---|---|---|
| C4/C3 | "Multi-branch inventory, POS and accounting on one exact-decimal ERP core" (hub) | `POSITIONING.md`, `README.md` |
| C11 | "Self-hosted ERP on PostgreSQL with forced row-level security" | `docs/software/architecture/rls-audit.md`, ADR-018 |
| C9 | "ERP REST API with an OpenAPI 3.1 contract, idempotency keys and signed webhooks" | `api/openapi.yaml`, `docs/software/integration/API-CONTRACT.md` |
| C13 | "ERP audit trail: same-transaction audit and immutable posted documents" | `docs/software/architecture/transaction-boundaries.md` |
| C10 | "A Rust/Axum modular monolith ERP: 14 modules, four containers, why not microservices" | ADR-018, `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` |
| C12 (problem-aware) | "How to evaluate ERP for multiple branches or warehouses — a checklist" (no vendor "vs" claims) | `research/03` §4 objections |
| C5/C6 (hold) | "Distributor / light-manufacturing scope: what ARIMA does today and what is post-MVP" | `ROADMAP.md` known limitations |
| C7/C8 | **Do not publish** until a localization decision + native-language review exist | — |

**Data-asset / magnet candidates (cheap):** (a) **Public module gap register** generated from
`docs/software/architecture/module-ownership.md` — nobody publishes an honest per-module "what is not built"
table; (b) downloadable **OpenAPI 3.1 spec** + a static contract viewer; (c) **opening-balance and
multi-warehouse rollout checklists** from `research/04`; (d) later: a seeded synthetic MMK demo dataset
(`research/05` experiment 4). No benchmark, pricing or customer numbers — none exist.

### 4.3 AEO/GEO (answer-engine) rules

- **Declarative first sentence** under each H1 — one answerable sentence ("ARIMA is a self-hosted,
  multi-tenant ERP core on PostgreSQL with forced row-level security and exact `NUMERIC` accounting.").
- Question-shaped H2s mirroring §1 stems; short paragraphs; spec tables (stack, modules, containers, limits);
  an explicit **"Honest limits"** block on every product page (`POSITIONING.md` wording is the source).
- `llms.txt` at the site root listing canonical architecture, API, limits and roadmap URLs `[pattern]`.
- JSON-LD only for content that is actually on the page (no FAQPage markup for content not rendered).
- Keep `api/openapi.yaml`, ADR-018 and `module-ownership.md` as **canonical public references** so AI answers
  cite them rather than infer.
- Cross-post technical write-ups with canonical links back to the docs origin (`research/05` §3.2) `[pattern]`.

### 4.4 Weekly content queue (starts only after the site + owner gates exist; 2 items/week, drafts in repo)

| Week | Item 1 | Item 2 | Cluster |
|---|---|---|---|
| 1 | Publish docs site skeleton (concepts, architecture, API, limits, roadmap) + sitemap/robots/llms.txt | Verify Search Console + submit sitemap (after owner approves analytics) | T2/T5/T7 |
| 2 | "Multi-branch inventory + POS + accounting core" hub page | Public module gap register page (from `module-ownership.md`) | C3/C4 |
| 3 | "Self-hosted ERP on PostgreSQL with forced RLS" | Technical write-up #1: forced RLS + transaction-local tenant context in Rust | C11/C2 |
| 4 | "ERP REST API: OpenAPI 3.1 + idempotency + outbox" | Generated OpenAPI reference site | C9 |
| 5 | "Audit trail and exact-decimal integrity" | Technical write-up #2: exact `NUMERIC` in SQLx without floats | C13 |
| 6 | "Evaluating ERP for multiple branches — checklist" | "Rust/Axum modular monolith ERP: four containers, not microservices" | C12/C10 |
| 7 | Playbook: opening balances for a multi-warehouse rollout | Playbook: least-privilege roles for branch and warehouse staff | C4/implementers |
| 8 | "What ARIMA does not do yet" (limits + roadmap, indexed deliberately) | Review: Search Console queries/impressions vs the buyer-fit filter; prune non-fitting clusters | C12/C1 filter |

Rule: **one page = one query family**, no thin doorway pages, no generated pages over unverified facts; every
page links the canonical repo docs.

## 5. Distribution & launch sequence

Stages gate on repo facts, not dates (`[repo]` `ROADMAP.md`, `research/05` §5 — experiments re-sequenced).

| Stage | Trigger gate (fact) | Do | Not yet |
|---|---|---|---|
| **S0 now (pre-v0.2.0)** | none | GitHub hygiene: repo description/topics, **LICENSE decision**, README "run locally" + honest-limits block; 5–8 founder-led discovery interviews; technical write-up #1 on dev.to/own blog with canonical link | No public marketing site, no SEO claims, no ads, no Show HN |
| **S1 docs origin** | owner approves publishing + claims list + domain/DNS | Stand up a static docs/marketing origin (§4.1 T2–T5), 4 hub pages (§4.2), robots/sitemap/llms.txt, analytics decision | Indexing the preview or API origin (never) |
| **S2 measurement** | S1 live ≥2 weeks | Search Console/Bing verified; baseline queries by cluster; buyer-fit filter applied to every query | Publishing volume numbers |
| **S3 demo** | frontend container deployed + non-pasted test login + seeded synthetic MMK tenant + reset/rate limits (`ROADMAP.md` P0) | Hosted preview labeled *preview, not production*; single CTA = demo/design-partner request | "Sign up free", pricing pages |
| **S4 partner/community** | S3 + 2–3 local implementer conversations | Partner kit (playbook, role matrix, demo script); industry-group demo with synthetic data | Reseller territory/economics |
| **S5 OSS launch** | LICENSE + one-command demo + tagged release with exact-head CI evidence | One honest Show HN / Rust+Postgres community post; release notes link qualification runs | Vote solicitation, repeat posting |

## 6. Measurement (only after S2; no baseline exists today)

- **Primary:** Search Console (domain property) — queries, impressions, CTR, landing pages grouped by cluster
  id; leading signal = pages getting impressions for **FIT-NOW** stems only.
- **Qualified enquiry** (`research/02` §4 filter) attributed via a documented form/landing path; log manually
  until analytics is approved. **No invented baselines or conversion rates.**
- **Kill/park rule:** a cluster is parked if traffic is free-only/technical (C2/C10) or needs capabilities
  ARIMA cannot honestly claim (C5–C8). Park ≠ delete: re-review after roadmap changes.

## 7. Anti-patterns (do not do, any channel)

- No invented testimonials, logos, metrics, customer counts, ratings, benchmark numbers or compliance
  certifications (CONSTITUTION.md Product rule) — GDPR/SOC 2/ISO remain *control obligations*, never claims.
- No doorway/thin generated pages, fake "best Odoo alternative" comparison pages, astroturf reviews, or
  backlink buying (`research/05` §4).
- No claiming payroll, tax engine, fixed assets, costing, picking/bins, CRM analytics, production login,
  billing or "production-ready" (`ROADMAP.md` known limitations).
- No indexed preview/API/token surfaces; no real tenant data in demos or AI tools.
- No publishing anything (site, domain, posts) without owner approval and a recorded rollback point.

## 8. Open questions for owner

1. **Publishing consent:** may `docs/software/**` (architecture, module gap register, roadmap) be published as-is on a public docs origin? Which file is the claims allowlist?
2. **LICENSE:** open source, source-available or proprietary? (Blocks S1/S5 and the "open-source ERP" cluster C2.)
3. **Marketing origin & domain:** which domain/host (the docs site must be separate from the preview origin)? Who controls DNS?
4. **Pricing:** is any pricing surface intended, or CTAs stay waitlist/design-partner only?
5. **Analytics:** which tool (or none), and consent/cookie policy in the MMK context?
6. **Localization:** is Burmese content + Myanmar tax/payment localization in scope (C7/C8), or should all local search be held?
7. **ICP priority:** developer/implementer audience first (C9/C10/C11) or SMB owner audience first (C3/C4)?
8. **Content owner:** who writes and approves external copy — including any quote attributed to a real pilot participant (written consent rule)?
9. **Budget/tools:** is a paid keyword/SERP tool (Ahrefs/SEMrush/Keyword Planner export) authorized for the §1 validation step, or stays free (Search Console + Bing Webmaster only)?
10. **Redirects/archival:** if a docs origin replaces the README as the public home, who owns the old-URL redirects?

## 9. Feed into `ROADMAP.md` → **Next** (proposed entries; apply in a separate roadmap change, not here)

- [ ] P1 — Owner decisions: LICENSE, public-claims allowlist, domain/DNS, analytics choice, localization scope (§8 items 1–5, 7).
- [ ] P1 — GitHub hygiene: repo description/topics, README "run locally" + honest-limits block (`research/05` exp. 1).
- [ ] P1 — Publish a **separate** static docs/marketing origin from `docs/` with sitemap.xml, robots.txt, llms.txt, OG + JSON-LD, canonical URLs — preview/API origin stays `noindex` (`robots.txt` `Disallow: /` unchanged).
- [ ] P1 — Write the four FIT-NOW hub pages (§4.2: C3/C4, C11, C9, C13) + public module gap register from `module-ownership.md`.
- [ ] P2 — Verify Search Console/Bing; record cluster-level baseline queries once the site is live (no volumes published without owner approval).
- [ ] P2 — Weekly content queue §4.4 (8 weeks) gated on owner approval; canonical-linked technical write-ups.
- [ ] P2 — Gate on S3: hosted preview with non-pasted test login + seeded synthetic MMK tenant before any demo CTA or launch post.
- [ ] P2 — Localization research (native Burmese keyword collection) before any C7/C8 target; paid keyword tool only if owner authorizes (§8 item 9).

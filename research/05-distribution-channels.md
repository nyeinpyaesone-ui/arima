# Research 05 — Launch and distribution channels (early-stage self-hosted / multi-tenant ERP)

- Date: 2026-12-31
- Worktree: `/home/devuser/workspace/arima-arch-alignment` (HEAD `076a0ff0`)
- Scope: launch/distribution for (a) MMK SMB buyers/implementers and (b) developer/OSS evaluators —
  GitHub, technical writeups, local partner/reseller networks, industry groups, direct outreach,
  docs/SEO, demo hosting — with anti-patterns/anti-ban notes and a prioritized experiment list.

## Confidence and source basis

| Tag | Meaning |
|---|---|
| `[repo]` | Repo evidence (file cited) or a live read-only check performed 2026-12-31. |
| `[pattern]` | Widely established go-to-market / OSS-distribution practice, stated generally. No invented metrics, quotes, followers, conversion rates or URLs. |
| `[inference]` | Our reasoning for ARIMA specifically; unvalidated. |
| Confidence | High / Medium / Low as marked per item. |

## 1. Starting position (grounded facts, 2026-12-31)

- Public GitHub repo `nyeinpyaesone-ui/arima` — verified via `gh repo view`: **PUBLIC**, **no LICENSE
  detected**, empty description, no license metadata. `[repo]`
- Product: Rust/Axum modular monolith, 14 modules, four-container topology (Rust Core, PostgreSQL,
  outbox worker, static nginx frontend), OpenAPI 3.1 contract, qualification CI, transactional outbox
  with signed webhooks; browser client is a **static preview** requiring a user-supplied OIDC token
  held in memory; **no production sign-in/session yet**. `[repo]` README.md, POSITIONING.md,
  web/README.md.
- No billing/subscription system; not a metered SaaS; currently internal/self-hosted. `[repo]`
  PROJECT.md §8.
- Railway development URL exists (`arima-api-development.up.railway.app`), but ROADMAP.md notes the
  frontend service deployment is blocked by a free-plan service limit; staging is not approved for
  production traffic; production still runs the Python compatibility runtime. `[repo]` PROJECT.md §10,
  ROADMAP.md.
- Honest limits are broad: no payroll, fixed assets, tax engine, FX, costing, picking/bins, CRM
  analytics, quotations, credit notes; no inbound webhook receiver implementation. `[repo]`
  POSITIONING.md, ROADMAP.md.
- Local onboarding path already exists: `bash scripts/arima-rust.sh up` → `/app/` preview, with a
  requirement for Docker/Podman + Rust toolchain; `docs/software/user/USER-GUIDE.md` and
  `docs/agents/DEVELOPER-GUIDE.md` are entry points. `[repo]` README.md.

Implication `[inference]`: ARIMA is currently a **developer-evaluable project**, not a frictionless
self-serve product. Distribution should first target (1) technical evaluators who can run Compose and
read an OpenAPI/architecture story, and (2) founder-led design partners in multi-branch,
multi-warehouse MMK SMBs. Mass-market launch is premature until production login, demo environment and
a licensing decision exist.

## 2. Audience split and message fit

| Audience | What they evaluate | Primary channel | Message that is true today `[repo]` |
|---|---|---|---|
| OSS / backend developers | Architecture, code quality, CI, self-host cost | GitHub, technical posts, Rust/Postgres communities | Single Rust/Axum modular monolith, forced RLS, exact `NUMERIC`, transactional outbox, OpenAPI + qualification CI |
| Evaluators / IT teams of SMBs | Can it run our branch/warehouse ops without chaos? | Direct outreach, partner demos, docs | Inventory + procurement + sales + POS(cash) + finance core on one tenant-isolated DB; **not** payroll/tax/fixed assets yet |
| Local implementers / accounting-IT firms | Repeatable implementation, supportability, margin | Partner conversations, industry groups | Clear module boundaries, role model, data/opening-balance playbook, 4-container deployment |
| Investors/community bystanders | Traction, customers | — (not a current goal) | Do not pitch unverified traction; constitution forbids invented metrics |

## 3. Channel analysis

### 3.1 GitHub / OSS evaluation — High confidence `[pattern]` + `[repo]`
- **Do first**: add a repository description/topics, decide and add a LICENSE (without a license the
  repo is "all rights reserved" by default, which blocks OSS adoption and many evaluators), README
  badges/link to the architecture docs and OpenAPI spec, and a short "run it locally in N commands"
  block (the existing `arima-rust.sh up` path). `[repo]` verified no LICENSE; README exists.
- Publish tagged releases with concise release notes and link the exact-head qualification evidence
  (CI run for that commit) — matching the repo's own rule that a claim requires exact-head evidence.
  `[repo]` CONSTITUTION.md; ERP-IMPLEMENTATION-ROADMAP.md.
- Use issues as a real backlog: label "good first issue", module-gap items (e.g. picking/bins, tax,
  admin routes), and architecture questions. Do not open issues/PRs on unrelated repos for visibility.
- Avoid: fake stars/follows, buying engagement, mass "please star" messages, overclaiming.

### 3.2 Technical writeups — High confidence `[pattern]`, Medium on reach
Topics uniquely supported by repo evidence (no invented benchmarks):
- "Forced Postgres RLS + transaction-local tenant context in a Rust multi-tenant API".
- "Exact NUMERIC money in SQLx without floats; same-transaction audit + idempotency".
- "Transactional outbox with leased claims and HS-JWT webhook signing without a broker".
- "Why a 4-container modular monolith instead of one service per ERP module" (ADR-018).
- "Qualification CI that rejects skipped DB tests and path-only OpenAPI coverage".
Distribution: dev.to/Hashnode/personal blog, Hacker News Show HN only when the local demo is truly
one-command and honest limits are stated, Rust community newsletters/forums, Postgres/self-hosting
communities. Cross-post with canonical links; disclose being the maintainer; follow each community's
self-promotion rules. `[pattern]`

### 3.3 Local partner / reseller networks (MMK SMB context) — Medium/Low confidence `[inference]`
- Likely early partners: local accounting/finance-service firms, SME IT support shops, POS hardware
  and retail-software resellers, hosting/cloud providers, and independent ERP/BI consultants. No
  verified list or market sizing was collected in this session.
- Start with **design partners**, not resellers: 2–5 pilot-minded firms that implement one branch at a
  time and give structured feedback. Reseller economics, territory, certification and support SLA
  require a licensing/trademark decision and a supportable product first.
- Partner kit (later): implementation playbook (research/04), role matrix, data-import templates,
  demo tenant script, pricing/support model, escalation path.
- Risk: partners may expect payroll/tax/local statutory reports ARIMA intentionally lacks; qualify
  scope honestly. `[repo]` POSITIONING.md anti-goals.

### 3.4 Industry groups — Medium/Low confidence `[inference]`
- Chambers of commerce, SME/ICT/software associations, accounting and retail/distribution trade
  groups, university/engineering networks in Myanmar: useful for trust and warm introductions, but
  language, offline-first habits and relationship-driven buying dominate. `[inference]` Low.
- Play: a talk/demo on "single source of truth for multi-branch stock and ledger without spreadsheets"
  with synthetic data only, plus honest limitations. Avoid qualified-compliance claims.

### 3.5 Direct outreach — Medium confidence `[pattern]` + `[inference]`
- Founder-led, low-volume outreach to multi-branch distributors/retailers/light manufacturers in the
  MMK context; qualify on branches, warehouses, stock-vs-ledger pain, current tools.
- Offer: 30-min workflow review + test-tenant walkthrough (not a live data-migration promise).
- Anti-spam: no scraped mass email/WhatsApp blasts, no unsolicited DM automation; honor consent and
  local anti-spam norms. Log leads in a spreadsheet/external tool (CRM module is partial). `[pattern]`

### 3.6 Docs / SEO — Medium confidence `[repo]` + `[pattern]`
- Existing docs (README, user guide, architecture, operations) are strong raw material; build a
  public docs/landing surface with problem-and-role pages (e.g. "opening balance checklist for
  multi-warehouse rollout", "least-privilege ERP roles", "self-hosted ERP on Postgres with RLS").
- Keyword demand is **not measured** here (no keyword tool data collected; do not invent volumes).
  Current API has indexable `/` and `/robots.txt` (`[repo]` PROJECT.md §7), but no public marketing
  site; the honest product boundary must stay on every page.
- Avoid fake comparison pages/astroturf reviews ("best Odoo alternative" without substantiation) and
  doorway pages.

### 3.7 Demo hosting — Medium confidence `[repo]` + `[inference]`
- Blocker: frictionless demo needs (a) a deployable frontend container without the free-plan service
  limit, (b) a way to authenticate without a pasted OIDC token (test issuer or seeded demo user), (c)
  seeded synthetic MMK tenant data, (d) reset policy and rate-limit/abuse controls. `[repo]` ROADMAP.md;
  web/README.md.
- Until then, the "demo" is local Compose (`arima-rust.sh up`) plus a recorded walkthrough and the
  existing dev URL if reachable; label it explicitly as preview, not production.
- Never expose a real tenant/production database in a demo; never imply preview workflows are
  qualified. `[repo]` README.md, USER-GUIDE.md.

## 4. Anti-patterns and anti-ban notes (all channels)

- **No fabricated trust signals** — no invented testimonials, logos, metrics, customer counts, user
  numbers, GitHub stars claims, or benchmark numbers (CONSTITUTION.md hard rule). Real pilot outcomes
  only with written owner approval and participant consent.
- **No engagement manipulation** — no bought stars/followers, vote rings, sockpuppet accounts, fake
  reviews, astroturf forum posts, or link drops without context.
- **No spam** — no scraped contact lists, mass cold email/WhatsApp/Telegram broadcasts, automated
  DM/issue campaigns, or repeated unsolicited follow-ups; respect platform rules (HN, Reddit,
  LinkedIn, GitHub acceptable-use) and local anti-spam law.
- **No overclaiming** — do not say "production-ready", "qualified", "tax compliant", "replaces
  Odoo/NetSuite" or similar; the repo's own honest-limits wording is the source of truth.
- **No privacy leaks** — demo data synthetic; never paste tokens, real tenant data, customer names or
  secrets into marketing/AI tools; avoid embedding personal identifiers in new public assets.
- **No license ambiguity / premature deployment** — no LICENSE exists yet (verified 2026-12-31);
  publishing/deploying requires explicit owner approval and a rollback point (CONSTITUTION.md).

## 5. Prioritized experiment list

Ranked by cost-to-learn; targets are experiment goals, **not** claimed results.

| # | Experiment | Audience / channel | When | Guardrails | Success signal (proposed) |
|---|---|---|---|---|---|
| 1 | Repo hygiene: description, topics, LICENSE decision, README "run locally" + honest-limits block | OSS evaluators / GitHub | Now | Owner decision on license; no overclaim | A technical visitor can start the stack and reach `/app/` without asking | 
| 2 | 5–8 founder-led discovery interviews (test-tenant walkthrough, no live data) | MMK multi-branch SMB operators / direct | Now (pre-v0.2.0) | No production traffic; consent; no fake case study | 3+ concrete workflow blockers/needs documented | 
| 3 | Technical writeup #1: forced RLS + exact NUMERIC in Rust/Postgres | Backend/OSS / dev.to, HN/Reddit later | Now | Disclose maintainer; no fabricated benchmarks | Qualified repo interest/issues/questions | 
| 4 | Reusable demo package: seeded synthetic MMK tenant + local Compose script + walkthrough doc | Evaluators / docs + GitHub | After v0.2.0 RC gates | Synthetic data only; preview label | Someone outside the team completes demo unaided | 
| 5 | Hosted preview/demo tenant with test OIDC login | SMB evaluators / direct + landing page | After frontend deploy + production-like login decision | Isolated tenant, reset/rate limits, no real data | 5+ scheduled demos completed | 
| 6 | Partner discovery conversations (2–3 local accounting/IT/POS firms) | Implementers / direct + industry groups | After pilot feedback | Scope honesty (no payroll/tax claims) | 1–2 partners agree to co-implement a pilot | 
| 7 | Public docs/landing pages for 2–3 problem queries (opening balances, multi-warehouse rollout, role matrix) | SMB/implementers / SEO + docs site | After demo | Honest boundaries; no thin doorway pages | Inbound qualified enquiries attributed to pages | 
| 8 | Show HN / Rust & Postgres community launch post | OSS devs / HN, Lobsters, newsletters | Only when 1-command demo + license + release exist | One-time, honest post; no vote solicitation | External issues/feedback, not vanity stars | 
| 9 | Industry-group talk/demo (synthetic data) | Local SMB/IT / events | Later | No qualified-compliance claims | Warm intros to 3 qualified prospects | 

## 6. Dependencies and blockers (repo-grounded)

- Owner decisions required: license (currently none), public positioning use of repo/hosted demo,
  any deployment/publishing (CONSTITUTION.md: production/publishing/staging need explicit approval).
- Product prerequisites for frictionless demo/hosted trial: production OIDC login/session, frontend
  deployment path without free-plan service limit, seeded synthetic tenant/reset, basic tenant/user
  provisioning (no identity-admin routes today). `[repo]` ROADMAP.md; module-ownership.md.
- Content prerequisites: keep messaging within POSITIONING.md ICP/anti-goals and ROADMAP.md honest
  limitations; do not market deferred capabilities (payroll, tax, fixed assets, costing, picking).
- Measurement: no analytics/search-volume data was collected here; define simple tracked signals per
  experiment before launch rather than inventing baselines.

## 7. Sources and limitations

- Repo facts: README.md, POSITIONING.md, PROJECT.md, CONSTITUTION.md, ROADMAP.md,
  ERP-IMPLEMENTATION-ROADMAP.md, USER-GUIDE.md, module-ownership.md, web/README.md; live
  `gh repo view` (PUBLIC, no license, empty description, 2026-12-31).
- Channel patterns from established OSS/GTM practice; no metric, policy or citation invented.
  Local Myanmar channel availability and buyer behaviour are **Low confidence / unverified**.

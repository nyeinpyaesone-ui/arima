# ARIMA — Research Dossier

Research run started 2026-12-31. **Goal: gather evidence and design a strategy, NOT implement.**
All external claims are marked with confidence/source basis; no live keyword volumes, Search
Console data, customer references, testimonials or invented metrics exist in this dossier.
Implementation and external changes require owner sign-off (see `CONSTITUTION.md`).

## Files
- `01-market-competitors.md` — market context, competitor/prior-art teardown and whitespace/threats
- `02-keyword-demand.md` — buyer search-moment hypotheses and buyer-fit filter (no live volumes)
- `03-audience-buyer-language.md` — ICP roles, pains, synthesized (non-quote) buyer language, objections
- `04-case-studies-playbooks.md` — SMB ERP rollout/implementation playbooks and failure modes
- `05-distribution-channels.md` — launch channels, anti-patterns, prioritized experiments
- `oss-scan.md` — ★ existing OSS/tools reuse scan + build-vs-adopt-vs-fork verdict
- `seo-strategy.md` — ★ go-to-market/SEO/AEO strategy and staged content plan
- `08-ANALYSIS-arima.md` — ★ CAPSTONE: synthesis + recommended strategy + open questions
- `10-execution-plan-grounded.md` — ★ plan grounded in the real repo/stack and ship state

## Method notes
- Sources: repo files at `origin/main` `2947f772` plus the architecture alignment worktree
  (`POSITIONING.md`, `PROJECT.md`, `CONSTITUTION.md`, `ROADMAP.md`, `DESIGN.md`,
  `docs/software/architecture/module-ownership.md`, `docs/software/operations/*`, `api/openapi.yaml`,
  `rust-api/`, `web/`, `migrations/versions/`, scripts and workflows). Public competitor/OSS facts
  are well-established general knowledge marked with confidence; no web-search/keyword-tool data
  was available (web search returned billing errors; no Search Console/Ads access).
- Raw dumps: none created; synthesis only. Keep any future `research/raw/` dumps out of context
  packs (already excluded in `.ship/context-policy.yml`).
- No fabricated numbers, quotes, URLs, customer names, or testimonials. Where a fact was not
  verified live it is labelled `VERIFY` or marked Low confidence. The public GitHub repo was
  inspected read-only via `gh repo view` on 2026-12-31 (public, no LICENSE, empty description).

## Status
- [x] Market / competitors (`01-market-competitors.md`)
- [x] Keyword / demand hypotheses (`02-keyword-demand.md`)
- [x] Audience / buyer language (`03-audience-buyer-language.md`)
- [x] Case studies / playbooks (`04-case-studies-playbooks.md`)
- [x] Distribution channels (`05-distribution-channels.md`)
- [x] OSS reuse scan + build-vs-adopt-vs-fork verdict (`oss-scan.md`)
- [x] SEO / go-to-market strategy (`seo-strategy.md`)
- [x] ★ Capstone analysis + strategy with open questions (`08-ANALYSIS-arima.md`)
- [x] ★ Grounded execution plan (`10-execution-plan-grounded.md`)
- [x] Owner sign-offs recorded in `.ship/state.yml` for phases 0/1/2 (`approved_by: "owner"`,
  `approved_at: "2026-12-31"`); dossier + DESIGN merged to `origin/main` via PR #184 (`6f3c976c`).
- [x] `DESIGN.md` direction chosen: **A — Ledger Desk** (dark mode not shipped today).
- [ ] ⛔ Phase-1 judge scorecard `.ship/gates/1_research.md` (in progress).
- [ ] ⛔ Remaining open questions answered (see below) — then exit-ready to Spec.

## Open questions for the owner (detail in capstone and execution plan)
1. Which product wedge/ICP emphasis for v0.2.0 communication: multi-branch inventory+POS+finance,
   forced-RLS multi-tenant/self-host, or API-first integration? (capstone recommends leading with
   exact-decimal multi-branch ops + ledger with forced RLS and first-class API)
2. Approve the rebased `feat/versioned-domain-events` slice and the owner-module interface order?
3. ~~Which `DESIGN.md` direction and dark mode?~~ Resolved: **A — Ledger Desk**, dark mode not
   shipped today.
4. License decision (repo has no LICENSE today), repo description/topics and public docs/demo?
5. Railway plan/service decision for the frontend container (4-service free-plan limit)?
6. OIDC issuer/client/redirect, webhook receiver URL/secret, and staging/production timing —
   who supplies and when?

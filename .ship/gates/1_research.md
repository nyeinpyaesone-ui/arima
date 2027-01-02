# Gate 1 — research (ARIMA, `/home/devuser/workspace/arima-arch-alignment`)

- graded: 2027-01-01
- artifacts: `research/_INDEX.md`, `research/01-market-competitors.md`,
  `research/02-keyword-demand.md`, `research/03-audience-buyer-language.md`,
  `research/04-case-studies-playbooks.md`, `research/05-distribution-channels.md`,
  `research/oss-scan.md`, `research/seo-strategy.md`, `research/08-ANALYSIS-arima.md`,
  `research/10-execution-plan-grounded.md`
- cross-checked: `POSITIONING.md`, `CONSTITUTION.md`, `PROJECT.md`, `ACCEPTANCE.md`, `DESIGN.md`,
  `ROADMAP.md`, `docs/software/architecture/module-ownership.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, `api/openapi.yaml`, `rust-api/`,
  `web/`, `migrations/versions/`, `audits/seo.md`, `deliverables/_HANDOFF.md`, `.ship/state.yml`
- verified against the tree: `api/openapi.yaml` = **137 paths / 189 operations** (counted) and
  `module-ownership.md:100` / `ROADMAP.md:15` both say "187 ops matched by 188 routes", matching the
  dossier; `rust-api/src/main.rs:275-301` = **27 `.merge(...::routes())`** calls; `robots()` at
  `main.rs:132-137` returns `Disallow: /`; `web/index.html:9` is `noindex,nofollow`; 39 files in
  `migrations/versions/` with head `0038_erp_crm_mfg_ext`; 45 `.rs` files under `rust-api/src`
  (incl. `bin/outbox-worker.rs`, `test_support.rs`); **13** `enqueue_outbox(` call sites across the 4
  producer modules plus 4 duplicated helpers, and
  `/home/devuser/workspace/arima-versioned-events/rust-api/src/domain_events.rs` exists with
  `DomainEvent::ALL: [_; 13]`; `module-ownership.md` §3 "88 application tables";
  `inventory.rs:1465` returns `RECONCILED`/`DRIFT_DETECTED`; `pos.rs:507` test
  `tender_creation_is_cash_only_until_provider_settlement_exists`; no `LICENSE*` at repo root;
  GitHub API `nyeinpyaesone-ui/arima` → `private:false, license:null, description:null`;
  `audits/seo.md`, `deliverables/_HANDOFF.md` (gated item 3 = analytics/domain verification),
  `scripts/qualification/postgres-recovery-smoke.sh`, `docs/software/architecture/rls-audit.md`,
  `transaction-boundaries.md`, ADR-015/017/018 all present; `.ship/context-policy.yml` excludes
  `research/raw` by built-in default. Live re-sample of the oss-scan numbers on 2027-01-01 matched
  every value checked: odoo **56,794** stars / `NOASSERTION` / pushed 2026-12-31, erpnext **42,694** /
  GPL-3.0, openboxes **954** / EPL-1.0 / pushed 2026-12-23, crates `utoipa` **81.9M** downloads,
  `rust_decimal` **206.9M**, `axa-transactional-outbox` **6,281** (created 2026-11-09), `r-harvest`
  **7,943**, `idempotent` **6,192**.

```
score: 80
threshold: 80
verdict: PASS
```

## Per-item

- **Evidence breadth & citations — 18/25.** Repo evidence is dense, date-stamped and accurate: the
  counts above (137/189, 27 routers, 39 revisions/`0038`, 88 tables, 45 `.rs`, 13 events, no LICENSE,
  `187/188` coverage) all reproduce exactly, `seo-strategy.md` cites real line anchors
  (`main.rs:132-137`, `web/index.html:7-10`, `DESIGN.md:11`) and `oss-scan.md` carries ~25 live
  GitHub/crates.io figures that I re-sampled 7-for-7 — not fabricated. Confidence legends
  (`High/Med/Low`), `[repo]`/`[pattern]`/`[inference]` tags, a "not done" list per file and explicit
  non-claims are consistently applied. Deductions: **no external citations with URLs for the market
  claims** (`01` is model knowledge about Odoo/ERPNext/Dynamics/Zoho with `VERIFY` markers and no
  links to the vendor docs/pricing/License pages it asserts), **zero citations in `04`** (every
  playbook is an uncited synthesis of "well-established public practice"). The scan proved outbound
  API access worked, yet no primary external source was fetched beyond OSS metadata. One factual
  slip: `10-execution-plan-grounded.md` §1 says state.yml has `signoffs: []`, while
  `.ship/state.yml:69-78` records owner signoffs for phases 0, 1, 2 (2026-12-31), and `_INDEX.md`
  still calls the phase-2 sign-off "pending" — the constitution's code↔doc trust rule applies.
- **Competitor/prior-art + reuse verdict — 19/20.** `01` tears down 10+ products (Odoo Community/
  Enterprise, ERPNext/Frappe, Dolibarr, Tryton, D365 BC, QuickBooks/Xero, NetSuite, Zoho One, SAP
  B1/Sage, inventory-SaaS, local Myanmar vendors, spreadsheets) on stack, licensing, strengths,
  limitations, and an explicit threat rating. `oss-scan.md` closes with a per-capability
  build/adopt/fork table, a 7-project candidate table with URLs/licence/maturity, a white-space list,
  a "reinvention risks — do NOT build" table, and a one-line bottom line ("adopt generic Rust
  primitives, build the domain + tenancy invariants, **fork nothing**") that the capstone §4 repeats.
  The Rust-ERP white-space check is stated with its own caveat (search-API noise, no code review).
  Deduction (1): threat ratings and prior-art judgments are unverified model knowledge and no OSS
  ERP was code-read (declared).
- **Buyer/keyword demand grounded in real sources — 12/20.** Honest and well-built, but ungrounded:
  `02` states up front that **all 14 clusters are hypotheses**, no keyword tool/Search Console/Ads
  data exists, and forbids pasting any number into copy; it derives clusters from the real ICP
  (`POSITIONING.md`), adds a 5-criterion buyer-fit filter + disqualifiers, per-cluster FIT-NOW /
  FIT-LATER / DO-NOT-TARGET verdicts, and a 6-instrument validation plan with pass/park signals. The
  no-fabrication guardrail is correct and is not penalised. What is missing is any real demand
  evidence: no SERP observation at all (`seo-strategy` §2 says "no SERP was fetched"), no competitor
  pricing/positioning page fetched, no forum/community/interview/search-trend signal, no English or
  Burmese query-stem collection — so the rubric's "grounded in real sources" is only met by repo
  documents and general knowledge. `seo-strategy` §0 gives genuine `[repo]` facts (surface list,
  `Disallow: /`, noindex) but those are supply-side, not demand.
- **Capstone strategy is decision-ready — 17/20.** `08-ANALYSIS-arima.md` §6 gives ONE recommendation
  per decision (recommended wedge, with A/B/C alternatives), an ordered product slice (land the
  rebased `.v1` event registry on exact-head CI → Inventory+Finance owner-module interfaces → defer
  the Cargo workspace split), delivery priorities (frontend container within the free-plan limit,
  OIDC end-to-end, real signed webhook receiver, keep production on Python until cutover gates), a
  deliberately narrowed go-to-market (S0 only), a 7-row risk→mitigation table, and an explicit
  "never hand-edit gate fields" pipeline rule. `10-execution-plan-grounded.md` adds an ordered
  sequence with evidence commands and named owner gates, grounded in real file/command references
  and an honest "no local DB tests / skipped ≠ passing" constraint. Deductions: workstreams A/B/C
  are labelled but not globally ranked, there is no measurable success criterion or effort/budget
  signal for the recommended strategy (beyond `POSITIONING.md`'s qualification-CI metric), and the
  wedge recommendation rests on the unvalidated demand hypotheses above.
- **Open questions for owner explicit — 14/15.** Blocking questions are stated in the capstone §8
  (labelled "blocking phase-1 exit"), repeated in `10` §7 and summarised in `_INDEX.md`, and each is
  decision-shaped with options: wedge A/B/C, code order approval, DESIGN direction + dark mode,
  LICENSE/public-surface approval, Railway free-plan 4-service limit (remove stray `ERP` service vs
  plan change), and who supplies OIDC issuer/audience/client + webhook URL/secret + staging/prod
  timing. `seo-strategy` §8 adds 10 owner questions (publishing consent/claims allowlist, domain/
  DNS, pricing surface, analytics, localization, ICP priority, content owner, budget) and
  `oss-scan` §4 adds 4 (license direction, `utoipa` retrofit, decimal boundary policy, deeper Rust
  ERP audit). Deduction (1): the four oss-scan questions are not consolidated into the capstone's
  list, so two real technical decisions (`utoipa` adoption, in-Rust decimal policy) are only
  discoverable in the scan itself.

## Notes (not blocking)

- Demand grounding is the sole weak item and the cause is environmental, not editorial: `02`/`seo-strategy`
  record web search returning HTTP 402 and no Search Console/Ads access, and the dossier refuses to
  invent volumes instead of padding. The gate passes on the strength of the other four items; the
  first real external demand evidence (Search Console + Keyword Planner, or even one live SERP/competitor
  page capture) should be added before any S1 publishing decision, not before phase 1.
- `research/` covers exactly the 10 files named in scope (no `research/raw/` dumps — declared, and
  `.ship/context-policy.yml` excludes that path by built-in default).
- `.ship/state.yml` was **not** modified by this grader (per instruction); it still carries no
  `1_research` entry and shows owner signoffs for phases 0–2 (2026-12-31) plus a stale
  `updated: 2026-12-23` header. Recording `judge.score` for phase 1 is the orchestrator's step.

## Blocking (if FAIL)

n/a — PASS at threshold (80 ≥ 80). Recommended (non-blocking) follow-ups before phase-2 exit:
(a) reconcile the `signoffs: []` claim in `research/10-execution-plan-grounded.md` §1 and the
"sign-off remains pending" line in `research/_INDEX.md` with `.ship/state.yml`;
(b) fold the four `oss-scan.md` open questions into the owner question list.

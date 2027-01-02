# 10 — Grounded execution plan (ARIMA target architecture and ship gaps)

Date: 2026-12-31 · Scope: how ARIMA gets from the current `origin/main` (`2947f772`) to the
owner-approved target in ADR-018 and through the remaining ship gates. Grounded in the actual
repo layout, files, commands and recorded pipeline state — not a generic ERP build plan. No code
or external change is approved by this document alone; owner approvals listed at the end remain
required.

## 1. Verified starting point (facts from this checkout / repo)

- **Runtime target:** Rust/Axum modular monolith `rust-api/` (`arima-api`), 45 `.rs` files, 27
  module routers merged once in `rust-api/src/main.rs`; bin-only crate, `Cargo.lock` committed.
- **Persistence:** PostgreSQL authoritative; Alembic `migrations/` single lineage, 39 revisions,
  head `0038_erp_crm_mfg_ext`, 88 application tables with forced RLS/grants.
- **Containers:** `rust-api/Dockerfile` (Rust Core), `Dockerfile.outbox-worker` (separate worker
  binary), `web/Dockerfile` + `web/nginx.conf.template` (separate frontend, ADR-017), PostgreSQL
  service. Local Compose remains `app-1`/`app-2`/nginx/db (+ optional worker/redis).
- **Contract:** `api/openapi.yaml` OpenAPI 3.1 — 137 paths / 189 operations; coverage script
  matches 189 implemented operations to 190 Rust routes (no contract-only operations).
- **Outbox events:** 4 producer modules (`erp_extensions.rs`, `human_rs.rs`, `manufacturing.rs`,
  `sales_crm.rs`) emit 13 unique unversioned event names through duplicated `enqueue_outbox`
  helpers; the rebased branch `feat/versioned-domain-events` (commits `8f4fbf44`, `ab4fb22b`,
  `252fdffd` on `2947f772` in `/home/devuser/workspace/arima-versioned-events`) introduces
  `rust-api/src/domain_events.rs` resolving all 13 names to canonical `.v1` types with read-only
  legacy aliases and no dual emit.
- **Known product gaps:** partial HR (no payroll/leave), Finance (no fixed assets/tax/FX/credit
  notes), Inventory (no costing/valuation/demand planning), Warehouse (no bins/picking),
  Manufacturing (no completion/material consumption/QC/costing), CRM (no pipeline analytics/
  service/quotes), Sales (no quotations/pricing engine), Reporting (0 owned tables; read-only
  financial reports), Integrations (no inbound receiver/MCP endpoint), Identity (no identity-admin
  routes); browser client is a static preview with in-memory PKCE or paste-token auth.
- **Ship pipeline state (`.ship/state.yml`):** owner sign-offs recorded for phases 0, 1, 2
  (`approved_by: "owner"`, `approved_at: "2026-12-31"`); phases 4–7 historically marked done;
  phase 8 `deploy` in_progress with `gate_passed: false`; phases 1–3 checks/judge records
  completed on 2027-01-01 (phase-1 judge 80/80 PASS, phase-2 judge 88/80 PASS); phase 9 monitor
  checks missing. `gate_check.py` currently blocks phase 8 on the current branch not being in CI
  branches (`main`) and any dirty worktree.

## 2. Workstream A — Land the architecture and event-contract slices

1. **Versioned `.v1` event registry (ready to land, owner approval required):**
   - Rebase `feat/versioned-domain-events` onto `origin/main` (done locally: `8f4fbf44`,
     `ab4fb22b`, `252fdffd`), keeping `domain_events.rs` + producer rewiring + worker test +
     outbox qualification script cleanup.
   - Verify remotely (GitHub-hosted qualification or authorized remote PostgreSQL/sandbox):
     fmt, clippy `-D warnings`, DB-backed tests, outbox worker qualification, OpenAPI coverage,
     Python parity. Static checks already pass locally (`cargo fmt --check`,
     `check-openapi-coverage.sh` 187/188, `validate-openapi.py`).
   - Merge to `main` after required checks green on exact head; update
     `docs/software/architecture/module-ownership.md`/ADR-018 status to record the registry as
     landed (remove "unmerged branch" wording).
2. **Owner-module application interfaces (next code slice, needs a plan):**
   - Identify every cross-module write (e.g. sales shipment/return and invoice posting touching
     inventory tables; POS touching inventory/accounting; manufacturing/people/CRM outbox
     helpers in `erp_extensions.rs`).
   - Extract owner-module application functions inside the existing transaction boundary —
     callers pass `&mut sqlx::Transaction` (or an owner-module context) and never issue SQL
     against another module's tables. Keep audit/idempotency/outbox committed atomically.
   - Start with Inventory (stock movements) and Finance (journal posting) as owners, because
     most cross-module writes converge there; add PostgreSQL integration tests proving rollback
     and cross-tenant rejection.
3. **Cargo workspace split (later, ADR-018 step 3):** only after interfaces and tests justify it.
   Split by bounded context with thin `arima-api` binary composition root; preserve flat-file/
   route registration rules, embedded `web/` for local dev and all contract scripts. Requires its
   own plan + remote full qualification (long build on 2-core sandbox — budget time).
4. **Reporting module depth:** keep reports read-only over ledger/subledger until an operational
   report catalog/schema ownership is scoped; no new schema without owning-module mapping.

## 3. Workstream B — Complete the four-container deployment and operations

1. **Frontend container deployment:** Railway development project (`erp`) currently has API,
   outbox worker, PostgreSQL, Redis + stray `ERP` service at the free-plan 4-service limit. To add
   the frontend service, the owner must approve removing/repurposing a stray service or adjusting
   plan; then deploy `web/Dockerfile` with `ARIMA_API_UPSTREAM` pointing at the private API origin,
   verify `/healthz`, `/app/`, `/app/config.json` and same-origin `/api/` proxy. Production
   cutover stays excluded until roadmap gates.
2. **OIDC end-to-end configuration:** set `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`,
   `ARIMA_OIDC_CLIENT_ID` (and JWKS/tenant claim as required) in the deployment secret store,
   register redirect URI `{frontend origin}/app/`, verify fail-closed behavior when misconfigured.
3. **Webhook receiver:** replace non-routable `https://example.invalid/arima-outbox` with a real
   HTTPS receiver, set a ≥32-char `ARIMA_OUTBOX_WEBHOOK_SECRET`, verify signed delivery and retry/
   dead-letter replay with the receiver fixture/contract tests.
4. **Staging and production gates:** Kubernetes staging manifests remain intentionally
   non-deployable until real image digests, `KUBE_CONFIG_STAGING`, `STAGING_KUBE_CONTEXT` and
   NetworkPolicy decisions are owner-provided; production remains on Railway Python runtime from
   root `Dockerfile` pending roadmap cutover approval. Prepare real backup/restore drill, alert
   channel and monitoring evidence for phase 9 only when infrastructure exists.

## 4. Workstream C — Close the ship pipeline gaps honestly

1. **Phase 1 research dossier:** complete `research/` (`_INDEX.md`, strands `01`–`05`,
   `oss-scan.md`, `seo-strategy.md`, capstone `08-ANALYSIS-arima.md`, this grounded plan);
   record `oss_verdict` check honestly once the OSS scan verdict exists; run `ship-gate-judge`
   with rubric score in `.ship/gates/1_research.md`; owner answers open questions and signs off
   phase 1 (cannot be self-approved).
2. **Phase 2 spec:** complete `CONSTITUTION.md` extension (already present), `PROJECT.md` with
   explicit local/staging/prod env matrix, `ACCEPTANCE.md` machine-checkable criteria,
   `DESIGN.md` (owner must choose direction A/B/C), `ROADMAP.md`, `production_runbook.md`;
   record `acceptance_machine_checkable`; run phase-2 judge into `.ship/gates/2_spec.md`; owner
   signs off scope and visual direction.
3. **Phase 3 build evidence:** existing `.github/workflows/ci.yml` covers fast contract gates;
   real build/test/lint/qualification/secret-scan jobs already live in
   `arima-core-qualification.yml`, `secret-scan.yml`, `security-scans.yml`,
   `dependency-security.yml`. Do not duplicate heavy qualification into `ci.yml` without an owner
   decision; either link/annotate or add only non-duplicative checks. Record `build`, `tests`,
   `lint`, `secret_scan`, `envs_wired` only from executed exact-head evidence (CI on a pushed
   head or authorized remote environment) — local static checks alone are not full evidence.
4. **Context packs/handoffs:** rebuild packs after artifact commits
   (`context_builder.py build <phase> .`), verify with `check`/`check-handoff`, keep them in
   `.ship/context/<run-id>/`. Do not hand-edit `.ship/state.yml` gate fields; use
   `gate_check.py <phase> . --apply` when a gate is genuinely green (owner sign-offs included).
5. **Phase 8/9:** phase 8 remains blocked until the work is on a CI-covered branch (`main`) and
   the deploy checks are recorded from real staging→prod promotion evidence; phase 9 checks
   (`alert_fires`, `error_review`, `metrics_tracked`, `backup_ok`, `docs_updated`, `next_queued`)
   require real production/monitoring infrastructure — do not fabricate them.

## 5. Near-term sequence and acceptance evidence

| Order | Action | Evidence / command | Owner gate |
|---|---|---|---|
| 1 | Commit phase-1/2 docs on `docs/architecture-goal-alignment` | `git status` clean, pre-commit/pre-commit gitleaks, YAML parse | local commit allowed; push/PR needs approval |
| 2 | Run phase-1/2 judges; record checks/judge in state | `.ship/gates/1_research.md`, `.ship/gates/2_spec.md`, `gate_check.py 1/2 .` | owner sign-offs phase 0/1/2 |
| 3 | Push branch and run exact-head CI (or remote sandbox verification) | qualification + secret-scan + release build green on head | push/PR approval |
| 4 | Land versioned event branch | remote fmt/clippy/tests/outbox/contract evidence | merge approval |
| 5 | Four-container dev deploy (frontend + OIDC + webhook) | `/healthz`, `/app/`, `/app/config.json`, proxied `/health/ready`, OIDC login, signed webhook delivery | Railway/OIDC/webhook owner approval and plan/resource decision |
| 6 | Phase-9 monitoring only after real production/staging operations exist | alert test, backup/restore drill, monitoring record | production cutover approval |

## 6. Risks and constraints

- **No local DB tests:** local Docker/PostgreSQL is unavailable; DB-backed Rust/Python/outbox
  evidence must come from exact-head GitHub CI or an authorized remote environment with required
  env vars (`RUST_DATABASE_URL`, `ARIMA_DB_ADMIN_URL`, `ARIMA_OUTBOX_DATABASE_URL`,
  `ARIMA_REQUIRE_DB_TESTS=1`). Skipped tests are not passing evidence.
- **Owner approvals:** pushing/merging/PRs, staging/production changes, Railway service/plan
  changes, and OIDC/webhook/secret changes require explicit owner approval; do not self-approve
  pipeline sign-offs or hand-edit gates.
- **Branch consistency:** `gate_check.py` warns/blocks when the current branch is not listed in
  CI workflow branches (`main` today) — resolve by merging/pushing to `main`, not by adding a
  throwaway branch to workflow triggers.
- **Scope discipline:** no microservice/container per module, no second migration system, no
  floating-point money, no out-of-scope ERP features without requirements/ADRs.
- **Source facts:** module gaps and event counts must be re-verified before landing code; the
  2026-12-30 design spec retains dated pre-alignment counts by intent.

## 7. Open questions for the owner (also listed in capstone)

1. Approve landing the rebased `feat/versioned-domain-events` branch first (after exact-head CI)?
2. Approve owner-module interface slice scope (Inventory + Finance first)?
3. Which `DESIGN.md` direction (A Ledger Desk / B Field Office / C Control Room), and dark mode?
4. License decision for the public repo (currently no LICENSE; community files exist on an
   unmerged branch) and whether to publish docs/demo externally?
5. Railway plan/4-service limit: remove/repurpose stray `ERP` service or change plan to deploy
   the frontend container?
6. Who supplies/approves OIDC issuer/client/redirect, webhook receiver URL/secret, and
   staging/production cutover timing?

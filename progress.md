# ARIMA ship pipeline — progress

Run: 2bd72b84433c · mode: standard · project: arima

## 2027-01-01 · Phase 1/2 artifacts landed and owner records updated

- PR #184 merged (`docs/architecture-goal-alignment` → `main`, merge commit `6f3c976c`): research
  dossier, `DESIGN.md`, `PROJECT.md` env matrix, `.ship/gates/2_spec.md` now on `origin/main`.
- `research/08-ANALYSIS-arima.md` capstone (strategy synthesis + open questions) added.
- `DESIGN.md` direction **A — Ledger Desk** chosen; dark mode not shipped today.
- Owner sign-offs recorded in `.ship/state.yml` for phases 0/1/2 (2026-12-31); phase-2 spec
  judge score 88 / threshold 80 PASS (`.ship/gates/2_spec.md`); phase-1 research judge
  scorecard `.ship/gates/1_research.md`.
- Context packs built for phases 1–8 under `.ship/context/2bd72b84433c/`.
- Still blocked on owner inputs: OIDC configuration, outbox webhook receiver/secret, Railway
  service-limit decision for the frontend container, and LICENSE decision.

## 2026-12-31 · Architecture and ship alignment

- Target architecture aligned to the owner-approved business-logic architecture: fourteen modules
  (Identity, Organization, Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing,
  HR, CRM, Reporting, Integrations, Audit), four logical layers inside the Rust Core, and a
  four-container topology (Rust Core, PostgreSQL, outbox worker, frontend).
- Added ADR-018 (accepted target, staged Approach B), `module-ownership.md` (files, 88 tables,
  permissions, 13 current event types, tests and gaps per module) and refreshed
  `BUSINESS-LOGIC-ARCHITECTURE.md`, `ARIMA-TARGET-ARCHITECTURE.md`, `repository-structure.md`,
  `module-pattern-audit.md`, `stack-mapping.md`, docs index, README and AGENTS pointers.
- Ship phase-0 inventory completed with real project content: `POSITIONING.md`,
  `CONSTITUTION.md`, this `progress.md`, and `.github/workflows/ci.yml` (fast repository
  contract gates; complements qualification and secret scan). No raw template placeholders remain.
- Deferred phase-8 documentation authored: `PROJECT.md`, `ROADMAP.md`, `ACCEPTANCE.md`,
  `production_runbook.md`, `CLAUDE.md`.
- Frontend container follow-up: security scans now include `web/Dockerfile` trigger paths and
  the `arima-frontend:scan` image; trailing-slash proxy note added to `web/nginx.conf.template`.
- Not changed by this pass: `.ship/state.yml` gate fields (owner sign-off for phase 0 remains
  required and cannot be self-approved; gates 4–7 evidence records are historical).

## Delivery status snapshot

- `origin/main` at `2947f772` (PR #183 merged): separate frontend container (ADR-017) plus the
  existing Rust Core/PostgreSQL/outbox worker development deployment.
- Railway development deployment (`erp` project): API, outbox worker and PostgreSQL deployed;
  frontend service creation blocked by the free-plan resource limit (4 services).
- OIDC browser sign-in and live webhook delivery remain blocked on external configuration
  (`ARIMA_OIDC_*` values, registered redirect URI, routable HTTPS receiver).
- Versioned `.v1` event registry is implemented on an unmerged branch; workspace split and
  owner-module service interfaces remain staged follow-on plans.
- Live delivery status, blockers and release evidence are owned by
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`; pipeline history is in
  `.ship/progress.md`.

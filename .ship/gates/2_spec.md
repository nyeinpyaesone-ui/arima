# Gate 2 — spec (ARIMA, `/home/devuser/workspace/arima-arch-alignment`)

- graded: 2026-12-31
- artifacts: `CONSTITUTION.md`, `CLAUDE.md`, `PROJECT.md`, `ACCEPTANCE.md`, `DESIGN.md`, `ROADMAP.md`,
  `POSITIONING.md`, `production_runbook.md`, `docs/software/operations/environment-variables.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, `api/openapi.yaml`,
  `docs/software/architecture/module-ownership.md`
- verified against the tree: 39 Alembic revisions (head `0038_erp_crm_mfg_ext`), 27 `.merge(...)`
  module routers in `rust-api/src/main.rs`, all 88 tables summing exactly across the ownership index,
  `migrations/0020`, `0027`, `0029` read `ARIMA_DB_RUNTIME_USER`, `check-openapi-coverage.sh` /
  `validate-openapi.py` / `test-nginx-runtime.sh` present, `.env.example` matches the local column.

```
score: 88
threshold: 80
verdict: PASS
```

## Per-item

- **Data model + routes concrete — 22/25.** `PROJECT.md` §6 gives table families with named tables,
  exact-decimal `NUMERIC(20,4)` rule and forced RLS on "88 application tables"; the count reconciles
  exactly with `module-ownership.md` §3 (6+3+26+8+7+10+3+6+5+3+5+0+3+1+2 = 88) and the 39-revision
  lineage head `0038_erp_crm_mfg_ext`. `module-ownership.md` nails per-module files, owned tables,
  permission prefixes, emitted event types and gaps, with a re-runnable verification method.
  `api/openapi.yaml` is an authoritative OpenAPI 3.1 contract (health, `/metrics`, `/app/*`,
  `/api/v1/...` families). Deductions: the spec artifact's data model stops at table-family level —
  no key columns, FK/cardinality, state enum or index detail (deferred to migrations), and §7 routes
  are enumerated by family rather than as a list, so exact route shape is only in `openapi.yaml`.
- **Hard rules stated — 14/15.** `CONSTITUTION.md` carries 13 one-line project-specific rules (PG
  authoritative; single Alembic lineage; exact `NUMERIC`; forced RLS + transaction-local tenant
  context; fail-closed authz + same-tx audit; no tx across network, outbox dedupe; 14 module owners;
  4 containers; `.v1` events alias-only; no qualification from skipped/static/template evidence;
  no `--no-verify`; cutover needs owner approval) plus universal guardrails; `CLAUDE.md` restates the
  stack-specific subset and points back to the single source. Minor deduction: some rules are
  duplicated between the two files, and the secret/env rules are split out into
  `environment-variables.md` rather than restated in the one-line set.
- **Env matrix (local/staging/prod keys, secrets) — 13/15.** `PROJECT.md` §11 is a real matrix: ~22
  variable rows × local / staging / production columns plus an explicit "Secret?" column;
  `environment-variables.md` is a 30-row catalog with consumer and purpose for each key;
  `production_runbook.md` repeats the prod set. Staging/prod entries are stated by class/role rather
  than concrete values (correct — staging is not provisioned and values must never be fabricated).
  Deductions: (a) `environment-variables.md` says `ARIMA_DB_RUNTIME_USER` is required by migrations
  `0027` and `0029` only, while `migrations/0020_outbox_worker.py` also fails closed on it and
  `PROJECT.md` lists `0020/0027/0029` — a doc↔code mismatch the constitution says to fix; (b) no
  per-key statement of which env each key is *forbidden* in beyond the migrator/worker notes.
- **Acceptance criteria machine-checkable — 21/25.** `ACCEPTANCE.md` is the strongest artifact:
  the #1 core promise as Given-When-Then (stock receipt/issue atomicity + audit + idempotent replay +
  tenant isolation, and the cross-module order→ship→invoice path), 12 EARS bullets covering
  ubiquitous/event/state/unwanted/optional using "shall", 4 fenced Given-When-Then flows (tenant
  isolation, journal posting, POS tender/stock, outbox dead-letter replay), and a rule that every
  criterion must be observable via API/DB/CI/probe with unwanted cases mandatory. Deductions: no
  mapping from criterion → the concrete test node ID / script that proves it (QA must infer, e.g.
  `test_finance.py::...`, `rls-audit.sql`), and the file contains **no UI/browser acceptance
  criteria** at all — `DESIGN.md` sets mobile ~390px, loading/empty/error/not-connected states and
  accessibility as build non-negotiables but ACCEPTANCE.md never converts them into gradeable
  criteria, so the QA UI journey has nothing to check against.
- **Env plan local→staging→prod — 9/10.** `PROJECT.md` §10 (host/keys/URL/runtime per env) and the
  §11 closing paragraph state local disposable Compose with generated creds → staging prod-like
  Kubernetes (ADR-011/014), digest-pinned, manual deploy gated on owner inputs → production Railway
  on the Python compatibility runtime pending cutover gates, with "build once, promote the same
  immutable artifact" and "keep the previous deployment as the rollback point".
  `production_runbook.md` gives the ordered promote/verify/rollback steps and `ROADMAP.md` +
  runbook honestly record that staging manifests are intentionally non-deployable. Deduction: no
  inline promotion-gate checklist or per-env verification command in the plan itself (delegated to
  `KUBERNETES-STAGING-PLAN.md` / runbook), and the promotion gate is described but not defined as a
  machine-checkable condition.
- **Verification commands listed — 9/10.** `CLAUDE.md` §Verification lists the exact fail-fast chain
  (`cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`,
  `cargo test`, `check-openapi-coverage.sh`, `validate-openapi.py`, `ruff` + `pytest`) and names the
  DB-backed prerequisites; `module-ownership.md` §5 gives four re-runnable inspection commands for
  its own map; `.github/workflows/ci.yml` executes the fast contract gates; `production_runbook.md`
  §Deployment step 6 lists the endpoint probes (`/health/ready`, `/app/`, `/app/config.json`,
  `/healthz`, `/api/v1/me`). Deduction: no single inline list of the qualification/UI smoke commands
  (`run-rust-qualification.sh`, `test-nginx-runtime.sh`, `verify-pytest-results.py --forbid-skipped`
  with required node IDs) — those are discoverable but not stated in the spec artifacts, and
  "skipped tests are not evidence" is asserted without the exact `--require` invocation.

## Notes (not blocking)

- `DESIGN.md` records an **owner choice pending** (direction A/B/C, dark-mode scope, sign-off
  checkbox). That is an owner sign-off state, not artifact incompleteness — the file states the
  shipped baseline, tokens, wireframes and non-negotiables, and explicitly does not claim approval.
  The design item is not part of this rubric's 100 points.
- `.ship/state.yml` was not modified by the grader (per instruction); no `judge` entry is recorded
  for phase 2.

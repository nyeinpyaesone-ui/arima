# ARIMA — Remaining Implementation and Qualification Plan

**Repository:** `nyeinpyaesone-ui/arima`  
**Execution branch:** `feat/arima-platform-core`  
**Tracking PR:** [#1](https://github.com/nyeinpyaesone-ui/arima/pull/1)  
**Architecture:** Rust/Axum modular monolith; PostgreSQL is authoritative.  
**Status:** execution checklist; not a release approval. Last reconciled with `main` on 2026-12-01.

This plan records the remaining work from the current PR tree. Check an item only after its acceptance evidence exists at the exact commit being qualified. A source change, passing image build, queued workflow, or successful migration alone is not end-to-end qualification.

## Current verified baseline

- PR #1 is open, Draft, mergeable, and unmerged.
- Latest reconciliation commit: `6d077932352382dee321e1c02bd1ed8a46b00b45` (two-parent merge; first parent preserves PR history, second parent is `main` at `a44d260459e3dfa5c22f67b31d1ff4173f262e83`).
- Cleanup commit `de8713c` removed the unconsumed Dev Container image-publishing workflow and deduplicated the development `httpx` requirement.
- Retained GitHub Actions workflow: `.github/workflows/ci.yml`; it defines four jobs: `test`, `rust-api`, `supabase-hook`, and `devcontainer-smoke`.
- Latest checked PR-triggered run before reconciliation: `46545547327` on head `f2a310646bbd711d05eaeb3e0f752795e762f2ce`; it ended in `startup_failure` with zero jobs. This provides no code-level CI result. Reconciliation commit requires a new exact-head run.
- Rust currently exposes health/readiness and authenticated `GET /api/v1/me`. Accounting and inventory route tables in `docs/integration/API-CONTRACT.md` remain Python parity contracts, not Rust endpoints.
- Python/FastAPI and Alembic remain required as the current parity and migration baseline. Do not remove them before the Rust cutover gates below.
- Render service `arima-platform-api-5tmh` currently tracks `main`, uses the root Docker runtime, and reports `autoDeployTrigger: commit`. The repository `render.yaml` says `checksPass`; that source file has not changed the live service configuration.
- Redis is not currently provisioned or integrated in this repository. It remains optional and non-authoritative.

## Ordered execution checklist

### 0. Re-establish the exact baseline

- [x] Reconciled the existing feature branch with `main` using a two-parent merge commit; no branch recreation or force push was used.

- [x] Re-fetched PR #1, both branch refs, comparison metadata, changed-file list, and check runs before reconciliation; repeat before every subsequent implementation batch.
- [ ] Confirm every commit is added to the existing `feat/arima-platform-core` branch; do not create duplicate feature branches.
- [ ] Keep PR #1 Draft until exact-head CI and independent review pass.
- [ ] Record commit SHA, changed paths, test commands, run IDs, findings, and revert path for every batch.

**Exit evidence:** PR metadata and branch SHA agree; no unreviewed changes are overwritten.

### 1. Restore reliable CI execution

The failure signature is a workflow-level `startup_failure` with no job graph. Treat this as pre-job admission/registration/policy failure until GitHub provides a diagnostic; do not infer a code defect or claim a green source result. Check workflow registration/state, repository and organization Actions policy, workflow-file resolution on the event ref, check-suite metadata, and run timing. If self-service metadata remains empty, escalate the run ID, attempt, workflow ID, check-suite ID, timestamp, and commit SHA to GitHub Support.

- [ ] Investigate GitHub Actions pre-job `startup_failure` for run `46545547327` and subsequent exact-head runs.
- [ ] Capture run/attempt identifiers, timestamps, workflow ID, check-suite ID, and any request/correlation IDs exposed by GitHub; escalate to GitHub Support/repository administration if the failure occurs before job creation.
- [ ] Do not weaken required checks, remove security gates, or treat a zero-job run as a source pass.
- [ ] Obtain a fresh PR-triggered run after the platform issue is addressed.
- [ ] Require all four jobs—`test`, `rust-api`, `supabase-hook`, and `devcontainer-smoke`—to complete on the same head SHA.
- [ ] Preserve failure diagnostics and upload test reports without exposing credentials.

**Exit evidence:** exact-head workflow completed; every required job has a terminal successful result and inspectable logs.

### 2. Complete Rust identity and authorization parity

- [ ] Select the actual development OIDC provider and confirm issuer, audience, JWKS endpoint behavior, and UUID tenant-claim mapping; never invent values.
- [ ] Provision test issuer/subject identities and tenant role assignments in an isolated database.
- [ ] Verify signature algorithm allow-list, issuer/audience, expiry, issued-at, subject, key rotation, unknown key refresh, malformed claims, and unavailable JWKS behavior.
- [ ] Verify inactive users/tenants and unmapped identities fail closed.
- [ ] Verify permission checks are deny-by-default and tenant scoped on every protected route.
- [ ] Keep access/refresh lifecycle with the external OIDC provider; do not add local password or refresh-token endpoints without a separate decision.

**Exit evidence:** Rust integration tests exercise valid, invalid, expired, rotated-key, inactive-identity, missing-tenant, and insufficient-permission cases.

### 3. Port the accounting API to Rust

- [ ] Port chart-of-accounts create/list and accounting-period create/list/close routes from the documented parity contract.
- [ ] Port journal draft creation, posting, and journal detail.
- [ ] Preserve decimal-as-string API behavior and MMK default; do not use floating-point arithmetic for authoritative amounts.
- [ ] Enforce balanced double-entry, active-account rules, open-period/date boundaries, tenant foreign keys, and immutable posted journals in PostgreSQL.
- [ ] Put tenant context, permission decision, business write, audit event, and idempotency result in one PostgreSQL transaction.
- [ ] Use database constraints/locking for concurrent posting and period-close invariants.
- [ ] Add request/response, error, and OpenAPI contract tests against the Python parity behavior.

**Exit evidence:** all accounting routes pass Rust API contract and PostgreSQL integration tests under the dedicated runtime role, including concurrent duplicate and conflicting writes.

### 4. Port the inventory API to Rust

- [ ] Port warehouse and item create/list routes.
- [ ] Port receipt, issue, reservation, release, consume, balance, and movement routes.
- [ ] Preserve PostgreSQL-trigger-maintained balances and append-only movement history.
- [ ] Enforce reservation state transitions and stock availability under concurrent requests.
- [ ] Keep receipt unit cost as source data only until a costing/valuation method is explicitly selected.
- [ ] Include tenant context, RBAC, audit, and idempotency in the same transaction for every mutation.
- [ ] Add contract tests for insufficient stock, duplicate requests, invalid transitions, cross-tenant access, and concurrent reservation/consumption.

**Exit evidence:** Rust inventory behavior matches the documented parity contract and database invariants under concurrent integration tests.

### 5. Qualify database privilege and migration boundaries

- [ ] Keep the existing Alembic migration lineage until a separately reviewed Rust migration strategy is proven; do not create a second competing schema history.
- [ ] Provision separate migration-owner and application-runtime roles in an isolated qualification database.
- [ ] Prove the runtime role is non-superuser, `NOBYPASSRLS`, does not own protected tables, and has only required grants.
- [ ] Verify forced RLS on every tenant-owned table; test missing tenant context, tenant A versus tenant B reads/writes, foreign-key isolation, and pooled-connection context reset.
- [ ] Prove the runtime role cannot directly write trigger-maintained `stock_balances` or update/delete append-only audit and stock movement records.
- [ ] Run Rust tests as the actual runtime role, not the migration owner or database administrator.
- [ ] Verify the API process receives only the runtime connection; migration credentials must not be present in runtime configuration or logs.
- [ ] Test fresh database setup, upgrade from the supported prior schema, and data-preserving restore.

**Exit evidence:** catalog/grant evidence with secrets redacted, automated RLS/privilege tests under the runtime role, and migration/recovery rehearsal results.

### 6. Complete API, reliability, and security qualification

- [ ] Generate and review Rust OpenAPI; compare route paths, methods, schemas, status codes, and error shapes with `docs/integration/API-CONTRACT.md`.
- [ ] Add integration tests for same-transaction audit/idempotency, key reuse with a different payload, rollback behavior, and concurrent retries.
- [ ] Add tests for PostgreSQL outage, JWKS outage, startup failure, readiness failure, graceful shutdown, and bounded connection-pool behavior.
- [ ] Verify request size/time limits, structured redacted logs, tracing correlation, and health endpoints.
- [ ] Run dependency/security audits for Rust and retained Python migration dependencies; remove a dependency only after import/use and operational consumers are checked.
- [ ] Qualify the supported PostgreSQL major-version range; current CI uses PostgreSQL 18, while older compatibility claims remain unverified.

**Exit evidence:** full test suite, API contract suite, security review, concurrency suite, and documented failure/recovery behavior pass at one exact SHA.

### 7. Finish remaining ERP domain scope

Prioritize only after core identity, finance, inventory, and database gates pass:

- [ ] Procurement: vendors, purchase orders, receiving, partial receipt and supplier invoice matching.
- [ ] Fulfillment and returns: sales fulfillment, sales returns, purchase returns, and stock reversal rules.
- [ ] Warehouse operations: transfers, UOM conversion, lot/serial tracking where required.
- [ ] Finance operations: AP/AR, customer/supplier payments, cash/bank reconciliation, journal reversals, approvals, and financial reports.
- [ ] Select and document inventory costing/valuation before implementing valuation reports.
- [ ] Define branch-accounting and inter-branch transaction rules before adding branch ledger behavior.
- [ ] Defer HCM, CRM, manufacturing/MRP, forecasting, FX, and other domains until a scoped product decision and acceptance criteria exist.

**Exit evidence:** each domain has approved business rules, migration design, API contract, authorization model, audit/idempotency behavior, and end-to-end tests. Do not create empty modules or speculative services.

### 8. Stage and qualify the Rust deployment without touching production

- [ ] Build an immutable Rust image and record its digest; verify supported target architecture(s), non-root execution, and reproducible build inputs.
- [ ] Configure an isolated staging service/database using non-production credentials and the actual OIDC test provider.
- [ ] Verify Render port binding and `/health/ready` behavior with the Rust runtime.
- [ ] Confirm the live Render service's deployment trigger separately: current live state is `commit`, while the repository Blueprint declares `checksPass`.
- [ ] Review any proposed Render Blueprint sync and its exact resource diff before applying it; do not silently adopt/create services or change secrets.
- [ ] Run staging smoke, tenant isolation, financial/inventory concurrency, backup, restore, and rollback/forward-fix rehearsals.
- [ ] Obtain independent code/security review and explicit release approval before any production service change, migration, or cutover.

**Exit evidence:** staging deployment on an immutable digest, all qualification reports, verified backup/restore, reviewed Render plan, and explicit release approval. No production change is authorized by this checklist alone.

### 9. Remove Python only after Rust cutover is proven

- [ ] Confirm every required API route and behavior has Rust parity.
- [ ] Confirm OIDC/JWKS, RBAC, tenant RLS, audit, idempotency, accounting, inventory, runtime-role grants, migrations, observability, and recovery are qualified.
- [ ] Complete independent review and approved staging/cutover rehearsal.
- [ ] Switch the production image/runtime only under explicit release approval and a documented rollback plan.
- [ ] After stable cutover, remove Python application code, Python runtime dependencies, Python-only CI/Dev Container tooling, and obsolete compatibility tests in separate reviewable commits.
- [ ] Retain Alembic only if still the approved migration runner; do not remove migration tooling merely because the API runtime changed.

**Exit evidence:** Rust is the verified production runtime; no required production or migration path depends on Python; rollback and schema recovery remain proven.

## Redis boundary — conditional, not a prerequisite

- [ ] Do not provision Redis until a measured cache/coordination use case exists.
- [ ] If introduced, use it only for disposable cache, rate-limit, or coordination state with explicit TTL, invalidation, and outage behavior.
- [ ] Keep ledger entries, stock movements, balances, idempotency records, audit events, and approval state authoritative in PostgreSQL.
- [ ] Do not make financial correctness or request durability depend on Redis availability.
- [ ] Add Redis only with a documented owner, key/TTL model, security configuration, monitoring, failure tests, and cost justification.

## Change-control guardrails

- No new feature branches for this plan; continue on the existing PR branch.
- No deletion of Python, Alembic migrations, PostgreSQL data, or live Render resources before the stated gates.
- No production secrets, environment variables, database roles, migrations, service settings, or deployments are changed by documentation tasks.
- Do not add Kubernetes, RabbitMQ, Celery, Elasticsearch, microservices, or a frontend until an evidenced requirement justifies each.
- Keep PostgreSQL as business truth; Redis is optional coordination only.

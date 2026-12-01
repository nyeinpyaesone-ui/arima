# ARIMA — Remaining Implementation and Qualification Plan

**Repository:** `nyeinpyaesone-ui/arima`  
**Execution branch:** `feat/arima-platform-core`  
**Tracking PR:** [#1](https://github.com/nyeinpyaesone-ui/arima/pull/1)  
**Architecture:** Rust/Axum modular monolith; PostgreSQL is authoritative.  
**Status:** execution checklist; not a release approval. Last reconciled with `main` on 2026-12-01.

This plan records the remaining work from the current PR tree. Check an item only after its acceptance evidence exists at the exact commit being qualified. A source change, passing image build, queued workflow, or successful migration alone is not end-to-end qualification.

## Current verified baseline

- Latest implementation batch at prior head `c74e8acde2817dc68cb56fed753f2832deeb1290`: Rust accounting and inventory routers, transaction-scoped tenant context, permission checks, audit/idempotency writes, database-triggered stock movements, and initial concurrency/idempotency tests have been added. Exact-head compilation and integration qualification are still pending.
- Latest confirmed workflow runs `46562396073` (ARIMA CI) and `46562397162` (AI and Docker Tooling) on prior head `dfb530354ca35c36eac38881fa4c6a6c22346113` both ended `startup_failure` before job creation; each had zero jobs. No newer Actions run was returned for current head `689127bc772feba5669f752ef856143416c1107b`, so current-head qualification is unavailable.

- PR #1 is open, Draft, mergeable, and unmerged.
- The branch was reconciled with `main` using merge commit `6d077932352382dee321e1c02bd1ed8a46b00b45`; PR #1 currently targets `main` at `a44d260459e3dfa5c22f67b31d1ff4173f262e83`.
- Cleanup commit `de8713c` removed the unconsumed Dev Container image-publishing workflow and deduplicated the development `httpx` requirement.
- Two workflows are present: `.github/workflows/ci.yml` (four core validation jobs: `test`, `rust-api`, `supabase-hook`, `devcontainer-smoke`) and `.github/workflows/ai-docker-tooling.yml` (path-filtered Docker qualification plus opt-in AI, image-publish, and AWS deployment jobs). The latter is not a substitute for core CI.
- Current PR head at this review: `65c1cb6baddd06f57daa8b15efee4afe3bd9c58f`. Exact-head PR runs `46553034963` (ARIMA CI; workflow `435683956`; suite `125912031199`) and `46553036485` (AI and Docker Tooling; workflow `436377245`; suite `125912035051`) both ended `startup_failure` before job creation. The runs have no job logs and provide no source-level result. Re-run qualification only after the Actions admission/startup issue is resolved.
- Rust now has source implementations for accounting routes (`/api/v1/accounting/...`) and inventory routes (`/api/v1/inventory/...`) in addition to health/readiness and authenticated `GET /api/v1/me`. These handlers are not yet qualified by Rust compilation, exact-head CI, or API contract tests; Python remains the parity reference.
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

The failure signature is a workflow-level `startup_failure` with no job graph. Treat this as a GitHub Actions pre-job platform/admission failure until GitHub provides a diagnostic; do not infer a source defect or claim a green result. The repository owner is a personal GitHub account, so an organization-level Actions policy does not apply to this repository. Repository Settings → Actions → General remains unverified because the connected GitHub integration cannot read that administration endpoint. Verify Actions enablement, allowed actions, runner availability, and workflow permissions in the repository UI. If those settings are correct, submit the run evidence to GitHub Support and request backend investigation.

- [ ] Verify repository Settings → Actions → General and capture the relevant policy state; do not change policy as a workaround.
- [ ] Investigate exact-head runs `46553034963` and `46553036485` (both `startup_failure`, zero jobs); record workflow IDs `435683956` / `436377245`, check-suite IDs `125912031199` / `125912035051`, event `pull_request`, and head `65c1cb6baddd06f57daa8b15efee4afe3bd9c58f`.
- [ ] Capture request/correlation IDs and attempt/timing metadata if GitHub exposes them; if repository settings are correct, escalate the complete evidence to GitHub Support.
- [ ] Do not weaken required checks, remove security gates, or treat a zero-job run as a source pass.
- [ ] Obtain fresh PR-triggered runs for both workflows after the platform issue is addressed; confirm the path filter causes `AI and Docker Tooling` to run only when its declared paths are changed.
- [ ] Require all four core jobs—`test`, `rust-api`, `supabase-hook`, and `devcontainer-smoke`—to complete successfully on the same unchanged head SHA. Treat the optional AI/Docker workflow as a separate qualification, not a replacement for any core job.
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


## Execution order for the current PR head

1. **Actions admission gate:** repository owner verifies Settings → Actions → General. If enabled/allowed configuration is correct, escalate both recorded pre-job failures to GitHub Support. No workflow/job removal or permission weakening is an acceptable workaround.
2. **Exact-head CI gate:** trigger normal PR validation after admission is restored. Require the four named core jobs to pass on one unchanged SHA; preserve logs and JUnit/SQL evidence. Run the Docker path-filtered workflow only when its declared paths change or when explicitly dispatched for a justified validation.
3. **Rust security vertical slice:** finish OIDC issuer/audience/JWKS and tenant-claim mapping, then deny-by-default RBAC and tenant isolation tests using a non-owner `NOBYPASSRLS` runtime role. Keep migration-owner credentials isolated.
4. **Rust domain parity:** port accounting before inventory; include transaction-scoped audit/idempotency and concurrency tests. Do not remove the Python/Alembic parity baseline during this phase.
5. **Reliability and staging:** prove PostgreSQL outage behavior, backup/restore, immutable image and isolated staging. Review Render's live settings separately; do not mutate the existing service or deploy from this checklist.
6. **Independent review and release decision:** request fresh review after all code changes and exact-head checks. Keep PR Draft until the owner deliberately marks it ready; merge and production cutover remain separate approvals.


## Implementation batch — Rust domain API and database qualification foundation (2026-12-01)

Implementation commits on the existing feat/arima-platform-core branch, with no branch recreation:

- Rust finance routes: chart-of-accounts list/create, accounting-period list/create/close, journal list/create/detail/post. Writes require Idempotency-Key; request hashes, responses, audit events and business writes share the PostgreSQL transaction. Journal creation locks and validates the period, date range and active accounts. Period close locks the period and refuses closure while draft journals remain.
- Rust inventory routes: warehouse/item list/create, stock receipt/issue, reservation/release/consume, balance and movement reads. Mutations use granular seeded permission codes, tenant-scoped idempotency, same-transaction audit, active-entity checks and the existing PostgreSQL movement/reservation triggers.
- Rust identity/authorization: corrected the permission join to the migrated tenant-scoped role_permissions schema; added signed RS256/JWKS local-server tests for cache refresh, issuer, audience, expiry and issued-at claims, plus asymmetric algorithm allow-list and UUID tenant-claim tests. Every protected finance/inventory handler now revalidates the token, active identity and granular permission inside the same PostgreSQL transaction as its business read/write. Live provider configuration and full DB-backed auth endpoint tests remain pending.
- Added SQL catalog qualification for the runtime role's LOGIN/NOSUPERUSER/NOBYPASSRLS/NOCREATEDB/NOCREATEROLE/NOINHERIT flags, forced RLS across all 17 tenant-owned tables, protected table grants, and SECURITY DEFINER trigger function configuration.
- Hardened the RLS test role fixture so it preserves the runtime role's LOGIN state and re-applies the restricted grants after tests.
- Added Rust database-backed tests for idempotent replay/payload mismatch and concurrent stock issues; the existing Python parity suite already contains concurrent stock issue and concurrent journal idempotency tests.
- Added an isolated PostgreSQL 18 dump/restore smoke script, invoked by the Rust CI job only for the allow-listed test database names.
- Corrected the admin database URL in local Dev Container and Rust CI test configuration so SQLAlchemy parity tests authenticate with the actual admin password.

Not yet qualified: Rust formatting, Clippy, compilation, Rust tests, Python parity tests on the new exact head, database restore rehearsal, OpenAPI/response compatibility, signed OIDC/JWKS integration, real non-owner runtime endpoint tests, and all four required CI jobs. Runs 46562396073 and 46562397162 failed before job creation with zero jobs on the previous implementation head; the newer head has no returned Actions run. Do not mark any of the new code production-ready until these gates execute successfully on one exact SHA.
- Authorization consistency correction: the initial Rust route implementation performed its permission lookup in a separate transaction. This was corrected by adding authenticate_in_transaction/authorize_in_transaction and rechecking the principal and permission in the same transaction that contains the protected operation. The earlier pre-check remains fail-fast only; it is not the final authorization decision.


## Exact-head Actions status refresh — 2026-12-01

The current PR head is c74e8acde2817dc68cb56fed753f2832deeb1290. GitHub created three GitHub Actions check suites (125937485680, 125937493733, 125937497921); all three completed with startup_failure and zero check runs. No workflow job logs or artifacts are available. The only commit status returned is Vercel failure: “Deployment rate limited — retry in 24 hours.” Treat it as an external deployment status, not a CI test result. Keep the PR Draft; do not re-request or bypass zero-job workflows until Actions admission is restored.

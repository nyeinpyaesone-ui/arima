# ARIMA v0.1.0 Engineering Playbook

**Status:** working engineering standard for MVP v0.1.0  
**Applies to:** all human contributors, coding agents, reviewers, CI maintainers and release operators  
**Repository:** `nyeinpyaesone-ui/arima`  
**Target:** `main`

This playbook turns the requested engineering areas into one dependency-ordered operating model. It supplements the accepted ADRs and implementation roadmap; it does not certify implementation, authorize production changes, or supersede an accepted architecture decision.

## 1. Authority, scope and decision rules

### Source-of-truth order

When documents or agent instructions conflict, use this order:

1. Explicit user-approved scope and safety constraints for the current task.
2. Accepted ADRs and approved security/data policies.
3. This playbook for delivery process, project controls and cross-cutting engineering practice.
4. `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` for business-slice sequencing and domain acceptance gates.
5. `docs/software/architecture/ARIMA-TARGET-ARCHITECTURE.md` and `docs/software/architecture/repository-structure.md` for architectural boundaries and actual file ownership.
6. `README.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/CODING-STANDARDS.md`, API/environment contracts, and module-specific runbooks.
7. Issue/PR descriptions and comments, which are work records—not architecture authority.

If two authoritative sources conflict, stop the affected work, document the exact contradiction and propose a minimal ADR/document correction. Do not silently choose whichever text is convenient. Verify claims against source, migration history, tests, workflows and deployment configuration. Documentation is not proof that code works.

### MVP v0.1.0 outcome

Deliver a controlled, auditable Rust ERP application with qualified tenant isolation, core procurement/receiving, inventory, sales/fulfillment/returns, POS/payment controls, finance posting/reconciliation, and recoverable integration behavior. The release is a verified artifact and operational handover—not a count of merged PRs or implemented routes.

**Current runtime boundary:** Rust/Axum is the target backend; the Python/FastAPI application remains the compatibility and behavioral-parity reference until cutover gates pass. Alembic remains the authoritative migration lineage during the transition. Do not switch the production Dockerfile or live Railway runtime merely because Rust source exists.

**Explicitly deferred unless approved:** HCM/payroll, manufacturing/MRP, broad CRM, advanced forecasting, autonomous AI agents, microservices, message brokers, multi-region deployment, and new paid infrastructure. Redis remains optional and non-authoritative.

## 2. Architecture

- Use a Rust/Axum/Tokio modular monolith. Keep domain/application rules, HTTP transport, PostgreSQL persistence and external adapters separated by responsibility.
- PostgreSQL is the authoritative source of business, financial, identity-mapping, audit and durable outbox state.
- SQLx is the Rust data-access/transaction layer. Alembic under `migrations/` remains the one schema history until a separately reviewed and approved migration handover. Never run parallel migration histories.
- The OIDC identity provider is not the ERP authorization database. The API resolves tenant membership and permissions against trusted server-side records and enforces database RLS.
- The outbox is durable only when its event is committed in the same transaction as the business mutation. Delivery is at-least-once; receivers deduplicate by stable event identity.
- Redis, if later justified, may cache or coordinate. It must not own balances, journals, idempotency, approvals, durable queues or correctness locks.
- Do not introduce a broker, service split, Kubernetes, a new frontend stack or another database because a diagram depicts it. Require a measured need, operational owner, cost/free-tier check where relevant, threat model and accepted ADR first.
- External network calls never occur while holding a business database transaction. Use an outbox or a separately recoverable integration workflow.

**Architecture acceptance:** documented context boundaries; explicit data ownership; failure/timeout behavior; tenant/security boundary; transaction consistency; operational cost/ownership; and a testable migration/rollback path.

## 3. Project structure and ownership

Follow the actual repository map in `docs/software/architecture/repository-structure.md`.

- `rust-api/`: canonical Rust API crate and lockfile; keep current modules in place unless a behavior-preserving refactor is separately scoped.
- `app/`: Python compatibility/parity reference until cutover approval.
- `migrations/`: authoritative Alembic revisions; immutable after shared application.
- `api/openapi.yaml`: public API contract; keep synchronized with actual route behavior.
- `scripts/`, `scripts/qualification/`, `.github/workflows/`: reusable local and CI automation.
- `web/`: current dependency-free browser preview, not evidence of a completed React frontend.
- `docs/software/architecture/adr/`, `docs/agents/`, `docs/software/integration/`, `docs/software/operations/`: decisions, coding/developer guidance, contracts and operations.

Do not create empty target directories, placeholder packages, generated scaffolding or duplicate scripts just to make the tree look complete. Before moving a file, search imports, build paths, Docker/Render/Compose configuration, workflows, scripts, docs links and migration dependencies. Keep a coherent move in one reviewed change and preserve Git history.

## 4. Sprint setup and planning

Use short, reviewable iterations; choose sprint length based on contributor capacity rather than inventing a fixed calendar commitment. Each sprint must have:

1. One measurable outcome tied to an MVP release gate.
2. A ranked backlog with explicit dependencies and a named owner for each deliverable.
3. Acceptance criteria covering behavior, data integrity, tenant/security, tests, observability and rollback.
4. A capacity-aware plan; reserve capacity for CI failures, review feedback and integration defects.
5. A sprint goal and a small set of demonstrable increments—not a list of unrelated PRs.

Break work into independently reviewable vertical slices. A slice should normally include schema/migration, domain behavior, API contract, authorization, tests, telemetry and docs together. Split only where ownership or dependency boundaries make parallel work safe.

**Definition of ready:** user/business outcome, in-scope and out-of-scope behavior, state transitions, source-of-truth data, permissions/tenant impact, API impact, migration plan, tests, operational impact and acceptance evidence are understood.

**Definition of done:** exact-head checks pass; required review approvals exist; tests exercise real invariants; docs/runbooks are updated; migration and rollback/forward-recovery are understood; no unresolved blocking findings remain. “Merged” is not synonymous with “done.”

## 5. Environment setup

- Use the repository's pinned Rust toolchain and committed `rust-api/Cargo.lock`; dependency-sensitive Cargo commands use `--locked`.
- Bootstrap only an isolated local PostgreSQL/Dev Container environment using the checked-in scripts. Never point developer or CI bootstrap at production.
- Preserve the paired local credential file and PostgreSQL volume. Do not regenerate credentials against an existing persistent volume or delete a volume to fix a credential mismatch.
- Separate local administrator, migration-owner, application runtime, outbox-worker and read-only AI tool (`arima_ai`) roles. The API must not receive migration-owner or admin credentials; when `ARIMA_DB_AI_URL` is set, AI tool reads use the dedicated read-only role.
- Keep secrets out of Git, issue trackers, Notion, logs, images, build args and browser bundles. Use ignored local files for disposable development secrets and approved secret stores for hosted environments.
- Validate configuration names and semantics against `docs/software/operations/environment-variables.md`; do not invent values or copy production credentials into staging/development.
- CI uses disposable databases and synthetic credentials. Remote identity-provider, Render, Vercel, Railway or other hosted resources are not CI fixtures.
- No new hosted resource, paid plan, environment secret, database, service or deployment is created until the need, plan eligibility/free limits, owner and explicit authorization are established.

## 6. Development flow

For every task:

1. Read root `AGENTS.md`, this playbook, relevant ADRs, roadmap slice, full target files and nearby tests.
2. Inspect `git status --short`, `git diff`, `git diff --cached`, current branch and exact base/head commit.
3. Search for existing patterns, shared abstractions, route registrations, SQL constraints, migration history and CI checks before editing.
4. State the smallest implementation plan and expected files; keep changes within the approved scope.
5. Implement the domain rule at the owning layer. Keep HTTP handlers as transport/orchestration, not the only enforcement point.
6. Add or update tests with the implementation. Do not defer critical security or data-integrity tests to a later “cleanup.”
7. Run targeted checks, then all relevant local checks. Capture exact command, environment, commit and result.
8. Review the complete diff and full changed files; inspect untracked files and generated artifacts.
9. Commit with a meaningful scoped message, push to the existing task branch and update the existing PR/issue. Avoid duplicate branches/PRs.
10. Re-run and verify CI on the final exact commit. Address review feedback, then re-verify after every code change.

Do not claim a command ran if it was not run. Distinguish unavailable tools, startup failures, skipped tests, partial results and actual failures.

## 7. API contract

- The API prefix is `/api/v1` for business resources. Preserve documented service-route exceptions and actual router mounting behavior.
- `api/openapi.yaml` currently declares OpenAPI 3.1.0. Keep that version until parser, generator, validator and client compatibility have been tested; do not upgrade spec version merely because a newer version exists.
- Every registered route has an operation ID, request/response schema, auth/permission requirements, error semantics and examples where useful. Contract-only paths must be explicitly labelled and must not be described as implemented.
- Treat API changes as compatibility decisions. Prefer additive changes; document deprecation and removal windows. Do not silently rename fields, change decimal serialization, weaken validation or change status/error semantics.
- Use stable machine-readable error codes and safe messages. Never return SQL, stack traces, credentials or internal exception details.
- Mutations specify tenant scope, authorization, idempotency, transaction boundary, audit behavior and concurrency semantics.
- Webhooks require authenticated source, signature verification, timestamp/replay controls, stable event IDs, idempotent handling and bounded payloads.
- Validate actual request/response behavior against the contract; a path-presence script alone is not full contract conformance.

## 8. Database management

- PostgreSQL is the source of truth. Use exact `NUMERIC`/decimal arithmetic for money and quantities, explicit currency/unit semantics, UTC timestamps and documented rounding.
- Use tenant-aware primary/unique keys, foreign keys, indexes and constraints. Add RLS policies to every tenant-owned table and test with the real least-privilege runtime role.
- Runtime, worker and read-only AI roles must be non-superuser, `NOBYPASSRLS`, and must not own protected tables. Table owners and superusers can bypass ordinary RLS behavior; tests must not run only as an owner.
- Where required, enable and force RLS; validate both read and write policies. Missing tenant context must deny access, not fall back to a global tenant.
- Set tenant context transaction-locally (for example `set_config('app.tenant_id', ..., true)`) and keep it inside the same transaction as protected queries. Never store tenant context in pooled session state.
- Separate schema migration ownership from application runtime. Apply grants narrowly; worker access is limited to the documented outbox functions/tables, and AI role access is limited to allowlisted read-only supplier columns.
- Every migration has a single parent, deterministic upgrade and a tested downgrade or documented forward-recovery rationale. Never rename/reorder/rewrite a revision applied to a shared environment; add a forward migration.
- Test upgrade → downgrade → upgrade against disposable PostgreSQL, including populated fixtures where relevant. Check schema state and grants after each transition.
- Do not add SQLx migrations in parallel with Alembic during the migration period. Do not run remote migrations from CI or local bootstrap.

## 9. Security

Use OWASP ASVS 5.0.0 as the application verification baseline and NIST SP 800-218 SSDF 1.1 as the secure development lifecycle reference. Map applicable controls to tests/evidence; do not claim certification or blanket compliance from a checklist.

- Threat-model identity, tenant isolation, privileged roles, finance posting, inventory movement, payment/provider callbacks, exports, outbox delivery, AI and build/deploy credentials.
- Verify OIDC issuer, audience, signature algorithm, JWKS key, expiry and trusted subject/tenant mapping. Fail closed on absent, malformed, expired or unknown claims.
- Resolve authorization server-side. Never trust client-provided tenant IDs, roles, approval state, payment settlement status, prices, journal totals or stock availability.
- Enforce RLS as defense in depth with application permission checks. Test cross-tenant read/write attempts using the runtime role.
- Use least privilege for database, GitHub Actions, plugins, hosting and operational identities. Use short-lived OIDC federation where supported instead of long-lived cloud keys.
- Validate inputs; parameterize SQL; cap request sizes, timeouts, pagination and concurrency; protect against replay, SSRF, injection, mass assignment and insecure direct object references.
- Redact secrets, tokens, credentials, payment data and unnecessary personal data from logs, traces, audit payloads and error messages.
- Pin third-party GitHub Actions to verified full commit SHAs (or a repository-approved immutable lockfile mechanism); restrict `GITHUB_TOKEN` permissions to the minimum job needs.
- Document security exceptions with owner, scope, compensating control, expiry and review date. No silent bypasses.

## 10. Testing strategy

Use a layered strategy. A passing unit test cannot substitute for a database invariant test.

- **Unit:** pure domain rules, state transitions, calculations, validation, error mapping and idempotency decisions.
- **PostgreSQL integration:** real migrations, constraints, transaction rollback, RLS, runtime-role grants, triggers, uniqueness and query behavior against disposable PostgreSQL.
- **Security negative:** missing tenant, cross-tenant IDs, inactive membership, wrong role, spoofed approval/payment claims, revoked user and unauthorized export.
- **Concurrency:** competing stock reservations/issues, duplicate invoice/settlement posting, approval races, duplicate webhook/outbox claims and retry collisions.
- **Contract:** request/response schemas, status/error semantics, auth and permission behavior, pagination and compatibility.
- **End-to-end:** complete business journeys across API and the actual UI/client, with persisted state assertions.
- **Migration:** clean install, upgrade from supported predecessor, downgrade where safe, re-upgrade, data preservation and role/RLS checks.
- **Resilience/recovery:** process termination, database disconnect, retry, lease expiry, dead letter, restore and reconciliation.
- **Performance:** representative data volumes, query plans, load/concurrency and resource ceilings.

Tests must be deterministic, isolated, repeatable and assert business outcomes. Do not mock away the constraint, transaction, RLS policy or concurrency behavior being tested. Mark skipped/unavailable tests explicitly; skipped is not pass.

## 11. QA and acceptance

QA verifies acceptance criteria independently of implementation claims. For each business slice, test normal, boundary, invalid, unauthorized, duplicate, concurrent, partial-failure and recovery paths.

- Maintain a trace from requirement → issue → API/schema/code → test → CI result → review → release evidence.
- Verify persisted rows and accounting/inventory invariants, not only HTTP status codes.
- Reconcile subledgers/projections to their authoritative ledgers. Drift detection must not silently repair data.
- Validate tenant isolation with separate tenants and the actual runtime role.
- Test browser/client workflows against authenticated APIs; demo fixtures do not qualify as production business workflows.
- Record test environment, database version, seed/fixture version, exact SHA and artifacts.
- QA exit requires all critical acceptance criteria passed and no unresolved release-blocking defect.

## 12. Code review — mandatory procedure

The reviewer's primary responsibility is to find real defects introduced by the change. Review the diff in context; do not perform an unrelated whole-repository audit.

### Determine review scope

- **No argument:** review all working-tree changes. Run `git status --short`, `git diff`, `git diff --cached`; identify and read all untracked files.
- **Commit SHA:** inspect that commit with `git show --stat` and `git show --format=fuller`; review its full patch.
- **Branch name:** compare the named base branch with `HEAD` using `git diff <base>...HEAD` and inspect commit ancestry.
- **PR URL/number:** obtain PR metadata, base/head SHAs, changed files, commits, review threads and checks; use `gh pr view <number>` and `gh pr diff <number>` where available.

If repository access is unavailable, state the limitation and do not pretend to have reviewed the PR.

### Gather context before judging

1. Identify changed paths from the diff.
2. Read the entire changed file, not only the hunk; read relevant callers, callees, types, SQL, migrations, tests and configuration.
3. Read repository conventions (`AGENTS.md`, coding standards, ADRs, module docs and applicable runbooks).
4. Search for existing patterns and comparable flows.
5. Verify library/API behavior against pinned dependencies and authoritative documentation when uncertain.
6. Inspect untracked/new files and generated artifacts. Check for secrets and accidental scope expansion.
7. Trace the behavior through database, auth, transaction, error and external-integration boundaries.

### What to prioritize

1. Bugs: incorrect logic, missing/incorrect guards, invalid state transitions, data loss/corruption, edge cases, race conditions, transaction gaps and broken error handling.
2. Security: auth bypass, tenant leakage, RLS/grant errors, injection, secret exposure, replay, privilege escalation and unsafe trust of client/model input.
3. API/data compatibility: changed contracts, migration hazards, precision/rounding, serialization, idempotency and irreversible behavior.
4. Reliability: retry/timeout behavior, resource leaks, worker recovery, partial failure and observability needed to operate the change.
5. Performance only when a concrete realistic path is materially affected (for example unbounded quadratic work, N+1 queries or blocking I/O on a hot path).
6. Structure/conventions only when they create a real maintainability or correctness risk. Do not nitpick harmless style preferences.

### Before reporting a finding

- Review only issues introduced by the changed lines or made materially worse by them.
- Be certain. Reproduce or trace the realistic failure path; inspect surrounding logic before calling something a bug.
- State the conditions required for the issue to occur and its user/data/operational impact.
- If uncertain, say what is unverified; do not invent a hypothetical defect.
- Do not report generic praise, speculative risks, pre-existing defects or style-only preferences.
- Findings must be actionable and point to the smallest relevant changed-line range.

### Finding format and severity

Use this structure:

```text
[SEVERITY] Short, specific title
Scenario: When <concrete precondition/input/environment>...
Impact: <observable incorrect behavior, security exposure or data consequence>.
Evidence: <changed line/path and verified execution/data-flow reasoning>.
Fix: <smallest safe corrective action>.
```

Severity:
- **P0 / Critical:** exploitable systemic compromise, cross-tenant exposure at scale, unrecoverable critical data corruption or release-blocking catastrophic failure.
- **P1 / High:** realistic security bypass, financial/inventory corruption, data loss, or core workflow outage with material impact.
- **P2 / Medium:** bounded incorrect behavior, meaningful edge-case failure, degraded recovery or contract break with a viable workaround.
- **P3 / Low:** limited-impact defect or maintainability issue with a concrete future failure mode. Do not use P3 for subjective style.

A finding must explain exactly when it occurs. Do not overstate severity. If no actionable findings are confirmed, say so and list the validation performed and its limits.

### Review conclusion

Summarize: reviewed base/head SHAs; findings by severity; checks actually observed; checks missing/skipped/stale; residual risk; and whether the change is ready for approval. A reviewer must not approve a PR solely because CI is green, and must not call it qualified when required checks did not run on the exact head.

## 13. CI/CD

- CI is an admission and evidence system, not a green badge decoration. Every required workflow must start and finish on the exact PR head SHA.
- Separate fast static checks from PostgreSQL-backed integration, security and container qualification, but keep all required gates visible and required by branch policy.
- Report queued, skipped, cancelled, startup-failed, zero-job, stale-head and timed-out outcomes distinctly. None is a pass.
- Keep PR validation read-only. Use per-job least-privilege `permissions`; grant package publication only to a separate trusted release job.
- Pin actions immutably, use minimal checkout permissions, avoid untrusted pull-request code receiving secrets, and isolate privileged release workflows from untrusted PR execution.
- Use concurrency cancellation for superseded PR runs only when safe; do not cancel release or deployment work mid-critical operation.
- Cache dependencies for speed but never use caches as trusted artifacts. Lock dependencies and verify checksums/signatures where available.
- Publish artifacts only from protected trusted refs after required gates. Generate SBOM and provenance for release artifacts and retain them with the release.
- Diagnose runner provisioning, Actions admission, organization policy, workflow trigger, job matrix and dependency failures separately. Do not weaken a test or mark a check optional merely to get green.

## 14. Release management

A release is immutable and reproducible.

- Release candidate must identify source commit SHA, image digest, schema revision, dependency lockfiles, SBOM/provenance, test evidence and approvals.
- Use semantic versioning for public application/API release semantics; use a pre-release candidate while qualification is incomplete. Do not tag an unqualified commit as v0.1.0.
- Release notes describe delivered capabilities, limitations, breaking changes, security fixes, migration effects and rollback/recovery instructions.
- Verify the artifact that passed staging is the same digest promoted to production; do not rebuild a different image for production.
- Release approval is separate from merge approval. Require owner sign-off and independent security/domain/accounting approvals for relevant high-risk changes.
- Preserve the previous known-good artifact and deployment configuration for rollback. Database rollback is not assumed safe; use tested forward recovery when destructive downgrade is unsafe.

## 15. Deployment

- Development → CI → isolated staging → explicit production approval. Never skip environments to save time.
- Keep production on its currently approved runtime until Rust parity and cutover gates are complete.
- Staging must use production-like topology, auth, database roles, migrations, secrets handling, observability and recovery without copying production secrets/data unnecessarily.
- Use immutable image digests, non-root containers, minimal runtime images, health/readiness probes, graceful shutdown, resource limits and explicit network exposure.
- Database migrations are a separately controlled step with compatibility checks; use expand/contract where rolling compatibility requires it.
- Do not deploy from a mutable tag or unreviewed branch. Verify artifact provenance and exact SHA.
- No remote migration, production environment change, secret mutation, service creation or deployment without explicit authorization.

## 16. Monitoring and observability

- Emit structured, correlated logs with request/trace IDs; never log tokens, secrets, full payment credentials or unnecessary personal data.
- Monitor API availability/latency/error rates, database pool saturation/slow queries, auth failures, tenant authorization denials, outbox age/retries/dead letters, worker lease expiry and reconciliation drift.
- Define service-level indicators and objectives from business requirements and observed baselines; do not invent arbitrary SLO targets.
- Alert on user-impacting symptoms and actionable saturation/recovery thresholds, not every transient warning.
- Provide health endpoints with distinct liveness and readiness semantics. Readiness checks required dependencies; liveness should not restart a healthy process solely because a dependency is temporarily unavailable.
- Every alert has an owner, runbook, severity, escalation path and post-incident feedback loop.

## 17. Backup and recovery

- Define RPO/RTO with the business owner based on acceptable financial/operational loss and restoration time; do not assume defaults.
- Document database backup schedule, retention, encryption, access control, off-site/account separation and restore prerequisites.
- A backup is not verified until restored into an isolated environment and checked for schema, row counts/invariants, tenant isolation and application usability.
- Rehearse restore, migration recovery, application rollback, worker restart/replay, outbox deduplication and credential rotation.
- Protect backups as sensitive data; test that restore procedures do not accidentally connect to production or send real webhooks.
- Record last successful restore drill, exact backup identifier, elapsed time, gaps and accountable owner.

## 18. Maintenance and dependency lifecycle

- Keep Rust toolchain, Cargo lockfile, Python parity dependencies, container base images, GitHub Actions and third-party integrations pinned/reviewed.
- Monitor advisories and support windows; prioritize exploitable/high-impact vulnerabilities based on reachability and exposure.
- Upgrade dependencies in small coherent changes with regression, contract, migration and supply-chain checks.
- Remove dead code/config only after reference search and evidence that it is not required for compatibility, rollback or migration.
- Rotate secrets using documented ownership and overlap windows; never paste secret values into chat, PRs or logs.
- Review architecture exceptions, stale feature flags, unused credentials, runner configuration and runbooks periodically.

## 19. Documentation

Documentation must match implementation and have a named owner/source.

- ADRs capture context, options, decision, consequences, security/operations impact and supersession history.
- API and environment docs describe actual current contracts and configuration, not aspirational examples as live facts.
- Developer docs include reproducible setup, exact commands and prerequisites.
- Operational runbooks cover deploy, rollback, migrations, backup/restore, incident response, worker recovery and secret rotation.
- PRs update docs when behavior, configuration, API, schema, support status or operator response changes.
- Label planned, implemented, tested, independently reviewed and production-qualified states separately. Include dates/SHA for volatile status snapshots.
- Do not store secrets, personal data, production dumps or raw customer prompts in documentation systems.

## 20. Issue and work management

- GitHub issues/PRs hold implementation and code-review evidence; Linear holds prioritized execution ownership/dependencies; Notion holds durable project decisions and synthesized status. Avoid three competing copies of detailed task state.
- Every issue has a unique outcome, scope, owner, priority, acceptance criteria, dependencies, risk, test evidence and linked PR/ADR where applicable.
- Use explicit statuses such as Backlog, Ready, In Progress, Blocked, In Review, Done; define transition criteria and do not mark Done before acceptance evidence.
- One source issue may link to multiple PRs only when work is genuinely separable; avoid duplicate issues and duplicate PRs.
- Update records after material state changes, preserving exact SHA, evidence, decision and unresolved blocker. Do not mirror secrets or sensitive operational values into Linear/Notion.
- Close/retire stale branches and PRs only after comparing unique commits and preserving useful contributions. Never delete a branch solely because its PR is old.

## 21. Performance and capacity

- Establish a representative workload and baseline before optimizing. Measure p50/p95/p99 latency, throughput, database query count/latency, pool saturation, CPU/memory and error rates.
- Use query plans and representative cardinality to justify indexes. Validate index write overhead and migration lock behavior.
- Bound pagination, result sizes, request bodies, concurrency, connection pools, retries and external calls.
- Avoid N+1 queries, unbounded scans, synchronous network work on hot paths and expensive work inside database transactions.
- Test contention for stock, journal, payment, idempotency and outbox claims.
- Prefer simple measured improvements over premature caching, service splits or infrastructure. Redis must remain optional and correctness-independent.

## 22. Disaster recovery and continuity

Disaster recovery is broader than restoring a database.

- Identify failure scenarios: database loss/corruption, region/provider outage, credential compromise, bad migration, malicious release, unavailable identity provider, lost CI runner/build service and external payment/webhook outage.
- Define business impact, RTO/RPO, decision authority, communication owner, dependencies and recovery order for each material scenario.
- Maintain recovery access separate from routine deployment credentials; test break-glass access and rotate it after use.
- Recovery sequence must include infrastructure/configuration, database restore, schema verification, identity/tenant integrity, application artifact promotion, outbox reconciliation and business sign-off.
- Run tabletop exercises and technical drills; capture measured recovery time, data loss, manual steps and follow-up issues.
- Do not claim disaster recovery readiness from backup existence alone.

## 23. AI governance

- AI is optional decision support, not an authority for ERP state. The configured model/provider may be unavailable without preventing core ERP operations.
- Model output, retrieved content, MCP/plugin results and user-provided documents are untrusted input. Defend against prompt injection and data exfiltration.
- Every tool has a fixed schema, explicit caller permission, tenant-scoped data access, bounded result size, audit behavior and a testable denial path.
- No arbitrary SQL, shell, unrestricted HTTP, secret access, privilege escalation or hidden service identity.
- The model cannot approve its own proposal, post journals, settle payments, move stock, release orders or bypass maker-checker approval. Any future write integration must call existing domain services and approval workflows under the authenticated user's authorization.
- Minimize prompt/context data; do not persist raw prompts or secrets by default. Define retention, redaction, provider region/retention, model version, evaluation and incident handling before production enablement.
- Record model/provider/config version and tool decisions needed for audit without retaining unnecessary sensitive content.
- Require human review for consequential actions and provide a deterministic non-AI workflow.

## 24. Future roadmap and change control

Prioritize by dependency and risk, not novelty:

1. **Platform qualification:** restore reliable GitHub Actions admission/runners; pass exact-head Rust fmt, Clippy, compile, PostgreSQL tests, migration and Dev Container smoke.
2. **Security and data foundation:** prove OIDC/JWKS, tenant mapping, RLS, runtime/worker least privilege, audit/idempotency, migration provenance and cross-tenant negative tests.
3. **Procurement and inventory:** complete PO approval/receiving, UOM and traceability policy, movement/reservation/transfer/adjustment invariants, reconciliation and concurrency.
4. **Sales and fulfillment:** complete order-to-ship, returns, credit-note/disposition policy and atomic inventory/document effects.
5. **POS and finance:** complete cash-only manual acceptance, provider settlement/webhook/replay/reversal, session close, balanced journal posting, AP/AR aging and subledger-to-GL reconciliation.
6. **Integration/recovery:** qualify outbox receiver deduplication, worker crash/restart, leases, dead-letter handling, backup/restore and migration recovery.
7. **Staging/release:** authenticated end-to-end workflows, API contract conformance, observability/load baseline, independent security/domain/accounting approvals and immutable artifact promotion.
8. **Production cutover:** separate explicit decision after all prior evidence; preserve rollback and Python fallback until accepted.

### Sprint/workstream control

Parallelize only independent, non-overlapping work with clear file/schema ownership. A recommended allocation, subject to current PR scope and dependency checks:

- Security: tenant/RLS/role/migration provenance and authorization negative tests.
- CI/platform: runner admission, workflow triggers, exact-head checks and artifact integrity.
- Finance: aging, settlement, balanced posting and reconciliation.
- Inventory/POS: lifecycle, tender policy, stock concurrency and transaction tests.
- Documentation/release: reconcile ADRs, AGENTS, contracts, runbooks and release evidence.

Before concurrent assignment, inspect every branch/PR for overlapping files, migrations and API contracts. Assign a single owner for shared schema or router changes; integrate sequentially where conflicts or ordering matter. Do not create parallel work just to maximize agent count.

### MVP v0.1.0 release gates

All gates are conjunctive; no single green workflow or merged PR substitutes for them.

- [ ] **G0 — Reproducible platform:** Dev Container/Compose and CI admission succeed; exact-head locked Rust fmt/Clippy/build/tests pass; PostgreSQL 17 disposable qualification passes.
- [ ] **G1 — Database/security:** Alembic upgrade/downgrade/re-upgrade verified; runtime/worker/read-only AI roles are non-owner, non-superuser, NOBYPASSRLS; RLS deny-by-default and cross-tenant negative tests pass; OIDC/RBAC/tenant mapping independently reviewed.
- [ ] **G2 — Procurement/inventory:** source-linked receiving/returns, movement/reservation/transfer/adjustment, UOM policy, concurrency and ledger/balance reconciliation pass.
- [ ] **G3 — Sales/fulfillment:** order, shipment, return and related stock/document transitions are idempotent, atomic and tenant-isolated.
- [ ] **G4 — POS/finance:** manual cash acceptance restriction, verified non-cash settlement, webhook/replay/reversal policy, session close, balanced journal, AP/AR and subledger/GL reconciliation pass.
- [ ] **G5 — Integration/recovery:** outbox/receiver deduplication, worker restart/lease/dead-letter behavior and backup/restore/migration recovery are rehearsed.
- [ ] **G6 — Release evidence:** full OpenAPI request/response conformance, end-to-end tests, security review, performance baseline, telemetry/runbooks and independent domain/accounting approval are recorded against the exact artifact.
- [ ] **G7 — Cutover approval:** immutable artifact digest, schema revision, backup/restore proof, rollback/forward-recovery plan, operational owner and explicit production approval are present.

A gate is **BLOCKED** if required evidence is missing, stale, skipped, startup-failed or tied to another SHA. Record the blocker and owner; do not waive it by changing labels or prose.

## 25. Delivery status vocabulary

Use these terms consistently in PRs, issues, Notion and release notes:

- **PLANNED:** scoped and accepted, implementation not evidenced.
- **IMPLEMENTED:** source/configuration exists; behavior may still be untested.
- **TESTED:** named tests passed on a stated SHA/environment; state the coverage and gaps.
- **INDEPENDENTLY REVIEWED:** qualified reviewer approved the relevant diff/security/domain decision.
- **STAGING_QUALIFIED:** exact artifact/configuration passed the required staging scenarios and recovery checks.
- **RELEASE_APPROVED:** authorized release owner approved promotion with evidence.
- **PRODUCTION_DEPLOYED:** actual deployment verified by runtime evidence.
- **BLOCKED:** required prerequisite/evidence unavailable or failed.

Never promote a status based on source presence, documentation, a skipped job, an old run, a draft PR, or an unverified deployment claim.

## 26. Reference standards

Use stable versions and verify applicability before adopting new requirements:

- [OWASP ASVS 5.0.0](https://asvs.owasp.org/) — application security verification baseline.
- [NIST SP 800-218 SSDF 1.1](https://csrc.nist.gov/pubs/sp/800/218/final) — secure software development lifecycle practices.
- [OpenAPI Specification](https://spec.openapis.org/oas/) — API description; repository currently uses 3.1.0.
- [PostgreSQL Row Security Policies](https://www.postgresql.org/docs/current/ddl-rowsecurity.html) — database isolation semantics.
- [GitHub Actions secure use](https://docs.github.com/en/actions/security-for-github-actions/security-guides/security-hardening-for-github-actions) — workflow/action hardening.
- [SLSA provenance](https://slsa.dev/spec/v1.0/provenance) — build provenance and artifact traceability.

These standards guide evidence and controls; they do not imply ARIMA is certified or compliant.

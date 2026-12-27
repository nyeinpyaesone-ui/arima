# ARIMA Engineering Maintenance Loops

> Operational checklist for maintaining the ARIMA repository and qualifying MVP v0.1.0. This document is a repeatable execution aid, not a replacement for accepted architecture decisions, the Engineering Playbook, or the ERP Implementation Roadmap.

## Operating principle

Run each maintenance loop as:

**Inspect → Detect → Diagnose → Repair → Test → Review → Verify → Record → Repeat**

A task is complete only when its acceptance criteria and evidence are recorded. Missing evidence is **unverified**, not passed. Always qualify the exact commit SHA being proposed for integration.

## 1. Repository and contribution health

**When:** Each working session; perform a broader review weekly during active development.

- [ ] Fetch the latest default branch and record its exact commit SHA.
- [ ] Record the exact head SHA for every branch or PR being handled.
- [ ] Inspect working-tree state, changed files, commit history and branch divergence.
- [ ] Inventory open PRs, required reviews, unresolved review threads and required checks.
- [ ] Identify stale, duplicate, conflicting or abandoned branches; verify contribution value before retiring anything.
- [ ] Check whether work belongs in an existing branch/PR before creating new work.
- [ ] Review diffs for unrelated changes, generated artifacts, secrets and accidental file churn.
- [ ] Preserve Git history for approved file relocations.
- [ ] Record blockers, owners and next actions.

**Exit condition:** The current repository state and proposed scope are known; no destructive cleanup is based on stale inventory.

## 2. Developer environment and local runtime

**When:** Every environment, bootstrap, Dev Container or local-runtime change.

- [ ] Verify required host tools and versions before performing side effects.
- [ ] Verify Docker daemon and Compose availability distinctly from volume absence.
- [ ] Preserve existing PostgreSQL volumes and credentials; never regenerate credentials because inspection failed.
- [ ] Validate environment-variable precedence, host-port overrides and atomic .env updates.
- [ ] Verify file permissions and ensure local secrets remain untracked.
- [ ] Verify runtime, migrator and outbox connection settings are separate.
- [ ] Test a fresh environment setup.
- [ ] Test repeated/idempotent setup against an existing environment.
- [ ] Test interrupted setup, unavailable Docker, invalid configuration and recovery.
- [ ] Run the complete lifecycle: setup → check → build → start → readiness → stop → restart.
- [ ] Verify API process/PID recovery does not kill unrelated processes or start duplicate instances.
- [ ] Verify multi-instance routing and Nginx failover/recovery.

**Exit condition:** Fresh setup, repeat setup and recovery are reproducible without losing data or weakening role separation.

## 3. CI and automation

**When:** Every PR update, workflow change and default-branch update.

- [ ] Inspect workflow triggers, permissions, concurrency, runner labels and admission behavior.
- [ ] Verify action references and toolchain versions follow repository pinning policy.
- [ ] Diagnose runner/startup failures before rerunning jobs.
- [ ] Run formatting, linting, compilation and unit tests.
- [ ] Run PostgreSQL integration, migration and role-qualification tests.
- [ ] Run container/Dev Container smoke tests where required.
- [ ] Ensure test-fixture role grants preserve production least-privilege ACLs; fixtures must not widen runtime permissions.
- [ ] Inspect failed, skipped, cancelled and missing checks.
- [ ] Confirm each required result belongs to the exact current PR head SHA.
- [ ] Re-run only after identifying the cause or when evidence is stale.
- [ ] Record workflow run IDs, result, tested SHA and relevant logs.

**Exit condition:** All required checks pass on the exact candidate SHA; absent or stale checks remain blockers.

## 4. Database and migration integrity

**When:** Every schema, grant, policy, SQLx or database-role change.

- [ ] Confirm migration revision identifiers are unique.
- [ ] Confirm revision parent links form the intended lineage.
- [ ] Preserve already-applied migrations; do not rewrite deployed history.
- [ ] Reconcile competing migration branches before integration.
- [ ] Test upgrade, downgrade and re-upgrade on disposable PostgreSQL; where downgrade is unsafe, verify a documented forward-recovery strategy instead.
- [ ] Verify constraints, indexes, transaction boundaries and data consistency.
- [ ] Verify runtime credentials are non-owner, non-superuser and NOBYPASSRLS.
- [ ] Keep migration-owner credentials separate from runtime credentials.
- [ ] Verify outbox-worker privileges are narrowly scoped.
- [ ] Keep database test fixtures aligned with production role grants, including append-only outbox restrictions.
- [ ] Test forced RLS, tenant context and cross-tenant denial.
- [ ] Verify backup and restore procedures against a recoverable test database.

**Exit condition:** Migration lineage is deterministic and database access controls are demonstrated by tests.

## 5. Security and identity

**When:** Every authentication, authorization, RLS, secret, dependency or container-security change.

- [ ] Verify OIDC issuer, audience and JWKS validation.
- [ ] Verify authentication fails closed when required identity configuration is absent or invalid.
- [ ] Verify RBAC and tenant context are derived from trusted identity, not client-supplied tenant claims.
- [ ] Test unauthenticated, unauthorized and cross-tenant API requests.
- [ ] Review database grants, RLS policies, exposed schemas and security-definer functions.
- [ ] Check that secrets are not committed, logged or embedded in images.
- [ ] Review dependency and container vulnerability findings.
- [ ] Obtain independent security review for sensitive authorization or migration changes.
- [ ] Record residual risks and explicit remediation owners.

**Exit condition:** Security invariants are test-backed and independently reviewed where required.

## 6. Business-domain qualification

**When:** Every domain PR and cross-domain integration.

- [ ] Finance: verify double-entry balance, posting controls and journal integrity.
- [ ] Finance: verify settlement, aging and reconciliation behavior.
- [ ] Inventory: verify receipts, issues, reservations, transfers and adjustments.
- [ ] Inventory: verify concurrent updates and stock reconciliation.
- [ ] Procurement: verify supplier, purchase and supplier-advance workflows.
- [ ] Sales: verify order lifecycle, fulfillment, returns and POS workflows.
- [ ] Verify idempotency and duplicate-request behavior.
- [ ] Verify audit events and tenant isolation across domain boundaries.
- [ ] Run cross-domain transaction and regression tests.

**Exit condition:** Required domain workflows pass acceptance tests; a successful compile or isolated unit test is not sufficient.

## 7. Runtime, containers and delivery

**When:** Every deployment candidate or runtime architecture change.

- [ ] Build immutable API and outbox images from reviewed source.
- [ ] Verify image provenance and non-root execution.
- [ ] Verify health, readiness, graceful shutdown and process recovery.
- [ ] Test multi-instance routing, upstream failure and recovery.
- [ ] Verify outbox retry, delivery tracking, dead-letter/recovery and replay behavior.
- [ ] Verify logs, metrics and operational diagnostics.
- [ ] Test backup restoration and rollback procedures.
- [ ] Deploy to isolated staging before production.
- [ ] Run authenticated end-to-end tests against staging.
- [ ] Record artifact digests, deployment revision, test evidence and rollback target.

**Exit condition:** Staging behavior and recovery are verified for the exact immutable candidate artifacts.

## 8. Documentation and repository organization

**When:** Every architecture, workflow, developer-experience or structural change.

- [ ] Reconcile README claims with the current implementation.
- [ ] Keep AGENTS.md, the Engineering Playbook, roadmap and developer guide consistent.
- [ ] Respect the established documentation authority hierarchy; README is an entry point, not a competing policy source.
- [ ] Identify misplaced, duplicated or obsolete files using repository-wide evidence.
- [ ] Search code, imports, CI, Docker, scripts, deployment manifests and documentation before moving files.
- [ ] Update every affected reference, hook and workflow path.
- [ ] Preserve Git history for approved moves.
- [ ] Verify commands, links, examples and environment-variable names.
- [ ] Run affected tests and inspect the complete final diff.

**Exit condition:** No broken references or contradictory instructions remain in the affected scope.

## 9. Release governance

**When:** Every release candidate.

- [ ] Confirm all required platform, database/security, domain, outbox/recovery and delivery gates have evidence.
- [ ] Confirm independent reviews and blocking findings are resolved.
- [ ] Confirm the release candidate SHA and artifact digests.
- [ ] Confirm staging acceptance and operational sign-off.
- [ ] Confirm backup, restore, rollback and incident procedures.
- [ ] Record known limitations and explicitly accepted non-blocking risks.
- [ ] Obtain explicit production cutover approval.
- [ ] Publish a release decision with evidence links.

**Exit condition:** Every mandatory release gate passes. A green workflow, merged PR or successful image build alone does not authorize production cutover.

## Suggested cadence

| Cadence | Minimum loop |
| --- | --- |
| Every working session | Repository state, exact SHAs, blockers and next actions |
| Every PR update | Diff review, targeted tests, required CI and review feedback |
| Daily during active integration | Failed/missing workflows, migration conflicts and blocked work |
| Weekly | Stale branches, dependency/security findings, documentation drift and contribution inventory |
| Every database change | Migration lineage, grants, RLS and recovery qualification |
| Every deployment candidate | Immutable artifacts, staging, health, failover and rollback |
| Every release candidate | Full acceptance gates and independent approval |

## Failure-handling loop

1. Capture the exact failing SHA, workflow/job, logs and relevant diff.
2. Reproduce the failure or establish why reproduction is unavailable.
3. Identify and document the root cause; distinguish source defects from runner, service or configuration failures.
4. Make the smallest scoped repair on the appropriate existing branch.
5. Run targeted regression tests, then the required broader suite.
6. Obtain the required independent review.
7. Verify the exact current head and all required checks.
8. Record the result. If any gate fails or evidence is missing, leave the task open and repeat from diagnosis.

Do not repeatedly rerun a failing workflow without a reason. Do not mark missing evidence as a pass.

## Required maintenance record

For each completed loop, record:

| Field | Required value |
| --- | --- |
| Repository | nyeinpyaesone-ui/arima |
| Base revision | Exact default-branch SHA |
| Work revision | Exact branch/PR head SHA |
| Scope | Files, services and workflows affected |
| Finding | Reproduced defect or verified maintenance need |
| Repair | Change summary and commit/PR link |
| Verification | Commands, tests, workflow run IDs and outcomes |
| Review | Reviewer and unresolved findings |
| Result | Pass, fail or blocked |
| Next action | Specific owner/action or explicit closure |

## Non-negotiable controls

- Missing, skipped or stale evidence is not a pass.
- Never qualify a PR using an outdated SHA.
- Never integrate unresolved migration collisions.
- Never use privileged database credentials for application behavior tests.
- Never delete branches or files before checking references and contribution value.
- Never bundle unrelated changes into a repair.
- Never switch production runtime to Rust before all required parity, security, staging and recovery gates pass.
- Never claim completion without verifiable evidence.

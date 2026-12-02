# ARIMA master architecture and execution plan

**Repository:** `nyeinpyaesone-ui/arima`  
**Default branch:** `arima`  
**Baseline HEAD:** `a74205092fb261690ef6797e21eba155a56e506b`  
**Reconciled:** 2026-12-03  
**Status:** operational plan, not production-readiness or release approval.

This is the current execution index for the requested architecture, project structure, sprint, environment, development flow, API, database, security, testing, QA, review, CI/CD, release, deployment, monitoring, recovery, maintenance, documentation, issue management, performance, AI governance and roadmap workstreams. It supersedes conflicting historical branch/PR/workflow snapshots in older documents. Historical source files and ADRs remain intact.

## 1. Verified live repository state

- Default branch is `arima`; inspected HEAD is `a74205092fb261690ef6797e21eba155a56e506b`.
- The tree has 118 entries, including `app/` (Python parity), `rust-api/` (Rust/Axum), `migrations/` (Alembic revisions 0001–0015), `tests/`, `scripts/`, `supabase/`, `.devcontainer/` and `docs/`.
- PR #1 is **closed and unmerged**; it is not an active merge target.
- PRs #3, #4 and #6 are open and target `main` or a stacked feature branch. Their current content concerns FastAPI/Supabase and must be reconciled with the accepted Rust/OIDC target before merge.
- No `.github/workflows/*.yml` or `.yaml` files are present in the current `arima` tree. `.github/WORKFLOW-CONFIG.md` describes historical workflows, not active files.
- The inspected HEAD has no reported status checks. This is unqualified, not passed.
- Rust source modules exist for authentication/domain, finance, inventory, procurement, commerce, treasury, settlement, fulfillment, POS and operations. Source presence is not proof of compilation or runtime correctness.
- Root `Dockerfile` and `render.yaml` still target Python/FastAPI. `rust-api/Dockerfile` does not switch the configured Render runtime.
- Dev Container uses a published GHCR image, PostgreSQL 18, Rust feature and VS Code tasks. No live Codespace build, database bootstrap or API run has been verified.
- Compose currently contains predictable fallback passwords (`local_admin_only`, `local_runtime_only`, `local_migrator_only`). Treat these strictly as local placeholders; shared Codespaces must use generated/injected per-environment credentials and fail closed if absent.
- `scripts/db/verify-runtime-security.sql` asserts a specific table/trigger inventory. Reconcile it against migrations 0001–0015 before trusting it as a release gate.

Sources: [default branch](https://github.com/nyeinpyaesone-ui/arima/tree/arima) · [HEAD](https://github.com/nyeinpyaesone-ui/arima/commit/a74205092fb261690ef6797e21eba155a56e506b) · [PR #1](https://github.com/nyeinpyaesone-ui/arima/pull/1) · [PR #3](https://github.com/nyeinpyaesone-ui/arima/pull/3) · [PR #4](https://github.com/nyeinpyaesone-ui/arima/pull/4) · [PR #6](https://github.com/nyeinpyaesone-ui/arima/pull/6).

## 2. Architecture

Accepted direction from ADR-008/009/010:
1. Rust stable + Axum + Tokio + SQLx is the canonical backend target; Python/FastAPI remains a temporary parity reference and migration dependency until explicit cutover.
2. Keep a modular monolith. No microservices without measured scale, ownership or isolation need.
3. PostgreSQL owns all authoritative identity, tenant, financial, stock, order, idempotency, audit and approval state.
4. Redis is optional cache/coordination only. Never make ledger, stock, audit or idempotency correctness depend on Redis.
5. Keep one Alembic migration lineage; do not introduce a competing SQLx migration history.
6. Tenant context, permission decision, business write, audit, idempotency and outbox event must share the correct PostgreSQL transaction.
7. Use exact decimal/Numeric values for money and quantities; no binary floating-point in authoritative calculations.
8. Posted/finalized records are immutable; corrections are explicit reversals/adjustments.
9. AI outputs are proposals, not authority. Policy, permission, approvals and transactions remain authoritative.
10. No production cutover, remote migration, secret/settings mutation, branch-protection change or release without separate explicit approval.

ADR-009 and ADR-010 are still marked proposed in their source files. Do not silently upgrade their decision status.

## 3. Project structure

Current source layout:
```text
.devcontainer/          Codespaces/VS Code environment
.github/actions/        reusable local action
.github/                workflow documentation; no active workflow YAML on arima
app/                    Python/FastAPI parity implementation
migrations/             single Alembic lineage (0001–0015)
rust-api/src/           Rust/Axum domain modules
scripts/db/             role provisioning and grants
supabase/               auth hook/migration support
tests/                  parity, auth, RLS, finance, inventory and health tests
docs/                   architecture, development, integration and operations
Dockerfile              current Python compatibility image
rust-api/Dockerfile     Rust image definition
render.yaml             currently points to root Python Dockerfile
```
There is no checked-in frontend application. Do not add frontend pipelines or empty scaffolding. Evolve Rust files toward bounded contexts incrementally: platform; finance; supply chain; people; manufacturing; customer; integrations; observability. A module refactor must preserve routes and behavior.

## 4. Sprint setup

One active sprint on existing `arima` branch; no new branches. Every task needs an issue, owner, acceptance criteria, tests and exact target SHA.

### Sprint 0 — qualification foundation (P0)
- Diagnose GitHub Actions repository/organization admission and runner policy; preserve support/request IDs for prior startup failures.
- Only after Actions is confirmed enabled, add a minimal core CI workflow with read-only permissions.
- Reconcile PR #3/#4/#6 FastAPI/Supabase work against Rust/OIDC architecture; do not blindly merge stacked PRs.
- Execute Rust fmt, Clippy, all-target build and tests in a real Codespace or CI runner.
- Run Alembic against disposable PostgreSQL 18; verify grants, forced RLS and runtime-role access.
- Generate/validate OpenAPI and compare all implemented routes with the API contract.
- Reconcile stale docs and current GitHub state.

Exit: all required jobs have inspectable terminal success on the same exact SHA.

### Sprint 1 — security and transaction integrity (P0/P1)
OIDC issuer/audience/JWKS/tenant claims; cross-tenant tests; inactive identity and permission-denial tests; runtime NOBYPASSRLS role; audit immutability; idempotency replay/payload mismatch; rollback; concurrent journal posting, stock issue/reservation, POS close, fulfillment and settlement.

### Sprint 2 — business workflow closure (P1)
Procure-to-pay; order-to-cash; supplier/customer payments and reversals; returns; transfers; UOM; branch controls; inventory valuation policy; bank/cash reconciliation; daily close and financial reporting.

### Sprint 3 — operations and release qualification (P1)
Immutable Rust image; isolated staging; OIDC test tenant; metrics/tracing/alerts; backup/restore; RPO/RTO measurement; independent security review; release and rollback/forward-fix rehearsal.

HCM, manufacturing/MRP and CRM remain later roadmap domains, not Sprint 0 blockers.

## 5. Environment setup and developer flow

Use separate identities:
- Bootstrap admin: disposable local database provisioning only.
- Migration owner: Alembic DDL only.
- Runtime user: non-superuser, NOBYPASSRLS, no ownership of protected tables.
- Rust API: `RUST_DATABASE_URL`; Python parity: `DATABASE_URL`; Alembic: `MIGRATION_DATABASE_URL`.
- OIDC: exact issuer, audience, JWKS endpoint and signed tenant claim. For Supabase, use admin-controlled `app_metadata.tenant_id`, never `user_metadata`.

Existing setup entrypoint: `bash scripts/dev-env-setup.sh --in-container`. Existing VS Code tasks provide bootstrap/full QA, Rust build, fmt, Clippy, tests and API run. Execute them inside a real Codespace/compatible container and preserve logs. This chat has not executed runtime commands.

Shared Codespaces must not rely on predictable Compose passwords. Generate unique environment credentials or inject them through Codespaces secrets; fail closed when required values are absent. Never copy production credentials into development. Keep all secrets out of Git, image layers, build arguments and logs.

## 6. API contract

- Public API prefix: `/api/v1`; OpenAPI 3.1 is the target machine-readable contract.
- Every route documents operationId, auth, permission, request/response schemas, status codes, errors and examples.
- UUID IDs; UTC ISO-8601 timestamps; decimal-string money/quantities backed by PostgreSQL NUMERIC.
- Stable error envelope with code, message, request/correlation ID and optional field violations; no SQL/stack/secret leakage.
- Tenant-scoped authorization on every protected route; deny by default.
- Retryable mutations require tenant-scoped Idempotency-Key and request fingerprint. Same payload replays; different payload conflicts.
- Business write, audit, idempotency and outbox commit or roll back together.
- Webhooks require transactional outbox, event IDs, HMAC signature, replay window, bounded retries and dead-letter visibility.
- MCP is an adapter over the same authorized application services; start read-only.
- A route is not supported merely because a source handler exists.

## 7. Database management

- PostgreSQL is authoritative; one Alembic history exists through 0015.
- Every tenant-owned table requires tenant key, indexes/constraints, forced RLS and documented policy.
- Separate migration owner and runtime user; runtime cannot own tables or bypass RLS.
- Stock balances are trigger-maintained; audit and stock movements are append-only.
- Use row locks or optimistic version checks for contested state transitions.
- Test fresh install, supported-version upgrade, migration safety and data-preserving restore.
- Never edit an applied migration; use a new revision and expand/migrate/contract.
- Reconcile `verify-runtime-security.sql` expected table/trigger inventory with actual migrations before treating it as a gate.

## 8. Security and AI governance

Security: asymmetric JWT signature, issuer/audience/expiry/subject validation, JWKS rotation, trusted tenant claim, inactive identity rejection, granular RBAC, forced RLS, least-privilege DB roles, same-transaction audit/idempotency, secret hygiene, dependency scanning, rate limits, input validation and redacted logs. Add CSRF controls if cookie-based browser auth is used.

AI controls:
- No model gets direct database access, production credentials or unrestricted tools.
- Treat model output and retrieved text as untrusted; validate schemas and source references.
- Human approval for journal posting, payments, payroll finalization, stock adjustment, master-data changes and deployments.
- Log model/provider/version, purpose, actor, evidence, approval and outcome without secrets or unnecessary personal data.
- Define retention, privacy, tenant isolation, prompt-injection boundaries and auditability before write-capable agents.
- AI actions must call the same application services and policy checks as normal users.

## 9. Testing strategy and QA

Required layers:
1. Unit: domain rules, decimal calculations, state transitions.
2. Contract: OpenAPI, error/status schemas and Python-to-Rust parity.
3. Integration: PostgreSQL, migrations, triggers, RLS and real runtime-role grants.
4. Security: JWT/JWKS edge cases, cross-tenant probes, permission matrix, secret/log scans.
5. Concurrency: idempotency, stock, journal posting, POS close and settlements.
6. E2E: procure-to-pay, order-to-cash, daily close and reconciliation.
7. Recovery: backup/restore, migration recovery, image rollback and forward fix.
8. Performance: reproducible workload, dataset, concurrency, p95/p99 and DB contention.

QA passes only with inspectable results tied to one exact SHA. Format checks or unit tests alone do not qualify the product.

## 10. Code review and issue management

Review actual diffs against ADRs, schema invariants, API contract, tenant boundaries, audit/idempotency and failure handling. Do not approve from generated summaries alone. Keep one issue per independently verifiable blocker and link exact SHA, PR, workflow and evidence. Priorities: P0 data/security/qualification admission; P1 core workflow; P2 enhancement. Update existing P0 issue #5 rather than creating a duplicate. PR #1 is closed/unmerged; reconcile #3/#4/#6 before any merge. No forced merge or branch recreation.

## 11. CI/CD, release and deployment

Current default branch has no workflow YAML under `.github/workflows/` and no reported status checks. The workflow inventory document is historical, not proof of active workflows. Diagnose Actions admission first. Then add core CI with:
- workflow/config lint;
- Python parity and Alembic tests;
- Rust fmt, Clippy with warnings denied, all-target build/tests;
- PostgreSQL integration with separate admin/migrator/runtime roles and forced RLS;
- isolated OIDC hook tests;
- Dev Container smoke;
- Rust image build and non-root/readiness smoke.

Validation jobs use minimal read-only permissions. No PAT or production credentials are required for ordinary CI. Publishing/deployment jobs remain separate and explicitly gated.

Release gates: exact-head CI green; independent code/security review; immutable image digest and SBOM; isolated staging; end-to-end smoke; verified backup/restore; migration compatibility; explicit release approval and rollback/forward-fix plan.

Do not change root Dockerfile or Render runtime to Rust until parity, staging and recovery gates pass. The current Render Blueprint points at the Python root Dockerfile. No deployment or live setting change is authorized by this plan.

## 12. Monitoring, maintenance and performance

Structured redacted logs with correlation IDs; request/error/latency p50/p95/p99; DB pool saturation, lock waits, slow queries, worker backlog and health. Alert on unbalanced journals, failed settlements, negative/over-reserved stock, stuck idempotency, delayed outbox delivery and daily-close variance. Every alert needs an owner, severity and runbook.

Patch dependencies, rotate credentials, review access, rehearse migrations and verify backups. Measure before optimizing. Bound SQLx pools to database capacity; avoid N+1 queries and unbounded result sets. Performance targets are not claims until workload and dataset are defined.

## 13. Backup, recovery and disaster recovery

Set business-approved RPO/RTO. Use encrypted, access-controlled backups with retention and integrity checks. Restore to isolated infrastructure and verify tenant isolation, ledger balances, stock balances, row counts and readiness. Record recovery time and data-loss window. Document point-in-time recovery, OIDC/JWKS outage, credential recovery and regional outage. Prefer image rollback plus forward fix; destructive downgrade is not the default financial-data recovery strategy.

## 14. Documentation and roadmap

Maintain README, ADR index, repository map, OpenAPI, environment contract, developer guide, DB/migration runbook, security model, QA matrix, release checklist, incident response, backup/restore and DR procedures.

Roadmap: (1) platform identity/tenant/audit/idempotency/API; (2) finance and daily close; (3) procure-to-pay/order-to-cash/inventory/warehouse/returns/fulfillment/valuation; (4) branch operations and approvals; (5) HCM/payroll with jurisdiction policy; (6) manufacturing/MRP/costing; (7) CRM/service/analytics; (8) governed AI capabilities, read-only first.

## 15. Blockers and definition of done

| Priority | Blocker | Acceptance evidence |
|---|---|---|
| P0 | Workflow YAML absent; Actions admission not diagnosed | admission confirmed; core workflow present; exact-head jobs run |
| P0 | Rust runtime not qualified | fmt, Clippy, build, unit/integration pass on one SHA |
| P0 | DB security inventory may be stale | migration/catalog reconciliation; runtime-role RLS tests |
| P0 | Deployment remains Python | Rust parity, staging, recovery, independent review and explicit cutover approval |
| P1 | FastAPI PRs conflict with Rust target | disposition and provider integration plan for #3/#4/#6 |
| P1 | Predictable Compose fallback passwords | unique generated/injected credentials and fail-closed shared setup |
| P1 | OpenAPI coverage not proven | route inventory and contract-drift tests |
| P1 | Backup/restore and DR unexecuted | restore evidence, measured RPO/RTO and runbook |
| P2 | HCM/MRP/CRM not complete | approved requirements and tested vertical slices |

**Definition of done:** code, schema, security, API contract, tests, observability, documentation and recovery behavior all pass at the same exact SHA. A plan, folder or route stub alone never marks a capability complete.

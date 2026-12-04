# ARIMA v1.0.0 — Architecture and Implementation Baseline

**Status:** implementation specification; not a production-readiness declaration  
**Last reconciled:** 2026-12-01  
**Repository:** `nyeinpyaesone-ui/arima`  
**Current implementation branch:** `feat/arima-platform-core`

This document separates verified implementation from approved direction and future requirements. As of 2026-12-01, the backend target language has changed from Python to Rust under ADR-008; the Python API remains active only as the parity reference until an explicitly approved cutover. Do not mark a capability complete from a plan, schema, CI result, or Render resource alone; require end-to-end runtime evidence.

## 1. Source-of-truth and current state

- Default branch `main` is currently a minimal Python/FastAPI API bootstrap.
- The tenant security, OIDC, accounting, inventory, Alembic migrations and CI workflow are on open Draft PR #1, not on `main`.
- PR #1 latest implementation head: `c74e8acde2817dc68cb56fed753f2832deeb1290`. The existing feature branch was reconciled with `main` by two-parent merge commit `6d077932352382dee321e1c02bd1ed8a46b00b45`; first parent is the prior PR head and second parent is `main` at `a44d260459e3dfa5c22f67b31d1ff4173f262e83`. Current comparison: 177 commits ahead, 0 behind. The latest exact-head ARIMA CI runs `46552943857` (pull_request) and `46552939799` (push) both ended in `startup_failure` with zero jobs. No CI job-level results exist for this head. Earlier Python-only qualification at `8e0eae7d1c34940b970867e3bb58267a7b8b264c` passed Ruff, migrations through `0005_inventory_core` against PostgreSQL 18, and 35 pytest tests; that does not qualify the current Rust code.
- PR #1 remains open, Draft, and unmerged. Independent review submissions have not been verified after the latest head changes; obtain a fresh independent review after exact-head CI succeeds.
- Render's current API service deploys `main` on commit. It has not deployed this feature branch.
- Package metadata says `1.0.0`; this is not evidence of a feature-complete or released v1.0.0 product.

Links: [repository](https://github.com/nyeinpyaesone-ui/arima) · [PR #1](https://github.com/nyeinpyaesone-ui/arima/pull/1) · [CI #165](https://github.com/nyeinpyaesone-ui/arima/actions/runs/46435330658) · [Render API](https://dashboard.render.com/web/srv-dc6n3c5g1s2s73d49kg0).

## 2. Canonical architecture decisions

### Accepted direction

1. **Rust-first target:** Rust stable, Axum, Tokio, SQLx/PostgreSQL, Serde and tracing. ADR-008 supersedes the earlier Python-first target-language decision. Python/FastAPI remains the temporary active reference implementation only while Rust reaches feature and security parity; it is not the long-term backend language.
2. **Modular monolith:** keep domain boundaries within one deployable application until measurable scale, team ownership, or isolation needs justify extraction.
3. **PostgreSQL is authoritative:** all financial and business state changes are transactionally committed in PostgreSQL.
4. **Redis is non-authoritative:** optional cache/coordination only; never the financial ledger or source of truth.
5. **AI cannot bypass controls:** AI outputs are proposals; permissions, business rules, approvals and database transactions remain authoritative.
6. **OIDC foundation:** provider-agnostic OIDC/JWKS access-token verification exists on PR #1. The ARIMA Supabase project has the tenant-membership projection table and restricted custom access-token hook applied. The Auth dashboard hook still requires activation; the hook emits top-level `tenant_id`, matching Rust configuration. No Auth users or membership rows exist, so real issuer/subject identities and tenant role assignments remain unprovisioned. See `docs/operations/supabase-auth-hook.md`.
7. **Database privilege separation:** application runtime uses a dedicated non-superuser, NOBYPASSRLS role that does not own protected tables. Alembic uses a separate migration-owner connection. Runtime must not directly write trigger-maintained `stock_balances`.
8. **Render Singapore:** current hosting target; existing live service remains on `main`. No feature-branch deployment is implied.

### ADR index

| ADR | Decision | Status |
|---|---|---|
| ADR-001 | Python/FastAPI async backend | User-approved; implemented on PR branch |
| ADR-002 | Modular monolith before microservices | Accepted project guardrail |
| ADR-003 | PostgreSQL authoritative; Redis non-authoritative | Accepted project guardrail |
| ADR-004 | External OIDC/JWKS identity | Supabase hook SQL deployed; dashboard activation and real identity provisioning pending |
| ADR-005 | Forced tenant RLS and separate runtime/migration DB roles | Required design; live-role qualification pending |
| ADR-006 | Render Singapore deployment target | Existing service; production qualification pending |
| ADR-007 | Timer/countdown application scope excluded | Supplied timer roadmap is not an ERP requirement |
| ADR-008 | Rust backend migration | Accepted; Rust vertical-slice port in progress, no runtime cutover |

Create individual dated ADR files under `docs/architecture/adr/` as decisions are formally recorded. Each ADR must state context, decision, alternatives, consequences, status, date and supersession. Preserve historical records and mark them superseded rather than deleting them.

## 3. Repository organization

### Current PR branch structure

```text
.github/workflows/ci.yml
app/                    # legacy Python reference API during Rust parity migration
rust-api/               # Rust/Axum migration target (initial health slice)
migrations/versions/     # Alembic 0001–0005
tests/                  # auth, RLS, finance, inventory, health and DB tests
Dockerfile
alembic.ini
pyproject.toml
requirements.txt
requirements-dev.txt
render.yaml
README.md
```

### Target structure (evolve incrementally; do not create empty scaffolding)

```text
app/
  api/v1/                # versioned HTTP routers and dependencies
  core/                  # configuration, logging, DB/session lifecycle
  platform/              # tenant, RBAC, audit, idempotency, outbox
  modules/<domain>/      # models, schemas, repositories, services, policies
  workers/               # optional durable async handlers
migrations/versions/
tests/{unit,integration,contract,e2e}/
docs/{architecture/adr,api,development,runbooks}/
.github/workflows/
```

Domain services own business rules. HTTP routers, database adapters, queue adapters, Render and AI integrations must not become the domain model. Add a frontend framework only after an explicit UI decision; no Next.js frontend is present in the inspected repository.

## 4. API and integration contracts

FastAPI generates OpenAPI at runtime: `/openapi.json` and Swagger UI `/docs`. No separately maintained OpenAPI contract file was present in the inspected tree.

Current PR branch route families:
- System/health: `GET /`, `GET /health/live`, `GET /health/ready`.
- Identity: protected `GET /api/v1/me`.
- Accounting: accounts, accounting periods, draft journals, posting and journal detail.
- Inventory: warehouses/items, receipt/issue movements, reservations, release/consumption, balances and movement history.

Do not document unimplemented routes as live.

Rules for new contracts:
- Version business routes under `/api/v1`; generate and review OpenAPI on every API change.
- Use typed request/response schemas, explicit status codes and stable error shapes. Document pagination, UTC timestamps, currency, decimal precision and validation.
- Require verified identity, tenant context and permission checks for tenant business data; deny by default.
- Every retryable write requires tenant-scoped `Idempotency-Key`; persist request hash and response; replay identical requests and reject key reuse with a different payload.
- Commit business state, audit event and idempotency result in the same PostgreSQL transaction.
- Enforce concurrency-sensitive invariants with database constraints and row locks, not only application checks.
- ACID is a database transaction guarantee, not an HTTP protocol or REST API.
- REST/OpenAPI is the synchronous public contract. WebSockets are not currently required; add only for a defined real-time workflow.
- MCP is an optional tool adapter, not a replacement for REST or authorization. If added, expose narrow operations through application services and preserve RBAC, approvals, audit and idempotency.
- Webhooks are not implemented. Future outbound webhooks should use a transactional outbox, stable event IDs, signed payloads, bounded exponential retries, delivery tracking and dead-letter handling. Inbound webhooks must verify signatures, enforce replay protection and deduplicate event IDs.

## 5. Database and migrations

PR #1 migrations:

| Revision | Scope |
|---|---|
| `0001_tenant_identity_audit` | tenant/user/role/permission, audit and idempotency foundation |
| `0002_tenant_rls` | forced RLS and fail-closed tenant policies |
| `0003_oidc_identities` | tenant-scoped external issuer/subject identities |
| `0004_finance_core` | accounts, periods, journals and journal lines |
| `0005_inventory_core` | warehouses, items, balances, movements and reservations |

CI and the Render development database currently use PostgreSQL 18. Compatibility with the supplied PostgreSQL 15.8 target has not been demonstrated. Define a maintained supported range and test both the minimum supported major and the Render major before claiming compatibility; do not pin an obsolete patch as the long-term standard.

Migration rules:
- One reviewed Alembic revision per coherent schema change; never edit an applied revision.
- Review tenant foreign keys, indexes, constraints, RLS policies and trigger ownership.
- Use expand/migrate/contract for changes overlapping running application versions.
- Test fresh install, upgrade, safe downgrade where possible, and data-preserving recovery.
- Do not blindly downgrade financial migrations after a failed deploy. Prefer image rollback plus forward fix; restore only under an approved recovery runbook.
- `MIGRATION_DATABASE_URL` is migration-only. The API receives only `DATABASE_URL` using the least-privilege runtime role.
- Never migrate Render development or production databases without separate approval and a recovery check.

## 6. Functional requirements and status

| Domain | Implemented on PR branch | Remaining |
|---|---|---|
| Finance | Tenant-safe chart of accounts, periods, draft/post journals, double-entry constraints, immutable posted journals, MMK default | AP, AR, invoices, payments, bank/cash reconciliation, fixed assets, budgets, statements, approvals, reversals, FX |
| HCM | None verified | employee directory/hierarchy, payroll/tax/benefits, time/leave/overtime, performance, recruitment, training |
| SCM | warehouse/SKU basics, receipt/issue, reservations, movement history, reorder/safety-stock fields | procurement, vendors, purchase orders/receiving, fulfillment, logistics, warehouse execution, returns/transfers, demand planning and valuation |
| Manufacturing/MRP | None verified | BOM/routings, MPS/capacity, MRP, work orders, shop floor, quality, costing and maintenance |
| CRM | None verified | contacts, leads/opportunities, pipeline, campaigns, service cases/SLAs, quotes and analytics |

Inventory receipt unit cost is stored as source data only; no costing/valuation method is selected. Branch accounting, UOM conversion, lot/serial, transfers, returns, purchase-order receiving and partial-receipt policy remain undecided. Resolve business rules before implementing these workflows.

## 7. Corrected technology baseline

| Component | Current direction / evidence |
|---|---|
| Python | 3.12.13 on PR Dockerfile and CI; main Dockerfile still uses floating `python:3.12-slim` |
| FastAPI | 0.115.0 on PR; main dependency is a range |
| Uvicorn | 0.34.0 on PR; supplied 0.30.6 is not current repo setting |
| SQLAlchemy | async 2.x; not pinned to 2.0.36 |
| PostgreSQL | 18 in CI and Render dev; PostgreSQL 15.8 compatibility unverified |
| Alembic | 1.14+ range on PR |
| Frontend | undecided/absent from inspected repo; Next.js 14 not evidenced |
| Redis | optional non-authoritative coordination; not provisioned |
| Celery/RabbitMQ | not implemented or selected |
| Elasticsearch | optional future module; absent |
| Docker | Dockerfile present; no Compose stack, BuildKit pin, image signing or GHCR publish workflow verified |
| Kubernetes | outside current v1.0.0 baseline unless justified |
| Render | Singapore Docker web service, Free plan, auto-deploy on commit |

The requested Debian Trixie base is not explicitly established in repository configuration. Verify the actual base-image OS and immutable digest before documenting it as guaranteed. Pin production images by digest when image publishing is introduced.

## 8. CI/CD and automation

Current PR workflow `.github/workflows/ci.yml` defines four jobs: `test` (Python lint, Alembic migration and pytest parity), `rust-api` (runtime-role PostgreSQL connectivity, Rust format, Clippy and tests), `supabase-hook` (isolated PostgreSQL hook migration/tests), and `devcontainer-smoke` (Compose startup, role bootstrap, migrations, parity tests and API readiness). The workflow exists on the PR branch and is not yet on `main`. Concurrency groups include the event name so corresponding push and pull-request runs do not cancel each other. Both the ARIMA CI and the separate AI/Docker workflow have repeatedly failed before job creation with `startup_failure`; latest inspected runs returned zero jobs. Repository/organization Actions policy and workflow registration diagnostics are not exposed by the current GitHub connector, so the root cause remains unverified. Do not treat this as a source pass or weaken checks.

Not verified: format check, type check, coverage threshold, dependency/secret scanning, image build/scan, SBOM, signature/provenance, GHCR publication, release tagging, staging gate, production approval, smoke/E2E, rollback automation.

Required sequence:
1. Validate source tree, configuration schema, dependency locks and generated artifacts.
2. Run lint/format/type/security checks and unit/contract tests.
3. Run PostgreSQL integration tests on the supported-version matrix, including RLS using a non-owner runtime role.
4. Generate and diff OpenAPI; reject unintended breaking changes.
5. Build and scan the container; generate SBOM/provenance; sign and publish immutable GHCR digest only after trusted checks.
6. Deploy staging by immutable digest after CI passes; run migrations as a separate one-off migration role, then smoke/E2E and recovery checks.
7. Production requires explicit approval, verified backup/restore, compatible migrations, health verification and a tested rollback/forward-fix plan.

Render currently auto-deploys each commit to `main` without waiting for GitHub checks (`autoDeployTrigger=commit`). This is a release-control gap. Change it to a checks-passing gate only after reviewing GitHub check integration and explicitly approving the Render configuration change.

“Atomic rollback” must not mean automatic destructive database downgrade. Use backward-compatible migrations, immutable image rollback and documented forward recovery.

## 9. Non-functional requirements: targets, not verified guarantees

- **Latency <200 ms:** define endpoint mix, payload, data volume, concurrency and p95/p99 before acceptance.
- **10+ concurrent users:** test real transaction contention using the production-like runtime DB role.
- **Horizontal scale:** keep API stateless; qualify DB pool limits, connection budgets, locks and idempotency first.
- **99.9% availability, RPO <1 hour, RTO <4 hours:** not established by the current Free Render service or temporary Free DB. Require production-grade resources, monitoring, backups and restore/failover exercises.
- **TLS 1.3/AES-256:** verify platform transport/storage settings; do not claim without evidence.
- **GDPR/CCPA/SOC 2/ISO 27001:** design alignment is not certification or legal compliance. Require data inventory, retention/deletion, access controls, incident response, vendor review and independent evidence.
- **>80% coverage:** configure coverage measurement and enforce a threshold; 35 passing tests do not establish coverage.
- **Observability:** structured JSON logs, request/correlation IDs, metrics, tracing, error reporting and actionable alerts remain to be qualified.

Security baseline: strict JWT issuer/audience/signature/expiry validation; tenant claim and issuer/subject provisioning; forced RLS; RBAC; immutable audit events; idempotency; least-privilege DB roles; TLS; secret rotation; dependency/image scanning; rate limits and restrictive CORS. Add CSRF controls where cookie-based browser authentication is used.

## 10. Coding standards and developer docs

Current PR settings: Ruff line length 100, Python target `py312`, pytest test path `tests`. CI runs `ruff check`; formatting, typing, coverage and security gates are not configured.

Conventions:
- Type annotations and Pydantic schemas at API boundaries.
- Async DB operations in request handlers; no blocking I/O in the event loop.
- Decimal/Numeric for money and quantities; never binary floating point for ledger values.
- UTC timestamps; explicit business timezone and currency rules.
- Domain services own business rules; routers translate HTTP only.
- Explicit transaction boundaries, tenant context, authorization, idempotency and audit on every business write.
- No secrets in source, logs, fixtures or docs.
- Test positive/negative paths, tenant isolation, permissions, retries, concurrency and migrations.

Required documentation: root README; architecture overview and ADR index; domain glossary/workflow diagrams; OpenAPI/auth guide; migration, seed and DB-role runbooks; local development/test guide; Docker/Render deploy and rollback guide; backup/restore and incident response; coding/review and release checklist.

## 11. Delivery order and release gates

1. **Foundation:** independent PR review; dedicated runtime/migration DB roles and non-owner RLS qualification; provider-specific OIDC issuer/audience/tenant-claim configuration and identity/role provisioning; PostgreSQL 15+18 compatibility matrix; generated OpenAPI diff; developer/security/recovery docs. CI #167 success is a branch check only; it does not qualify a live database role, external IdP, backup restore, or production hosting.
2. **Finance and procurement:** AP/AR, vendor/customer records, requisitions/PO/receiving, invoices/payments, posting/reconciliation and approvals. Define partial receipts, taxes, fiscal periods, numbering, branch and currency rules first.
3. **SCM and fulfillment:** transfers, returns, reservations, picking/packing/shipping, valuation method, UOM, lot/serial and replenishment.
4. **CRM:** contacts, leads, opportunities, quotes, campaigns, cases, SLAs and analytics.
5. **HCM:** employee lifecycle, time/leave, payroll, benefits, tax, performance, recruitment and training.
6. **Manufacturing:** BOM/routings, MPS/MRP, capacity, work orders, quality, costing and maintenance.
7. **Production qualification:** performance/load, tenant isolation, security review, monitoring/alerts, backup/restore, recovery rehearsal, operational manuals and release evidence.

A domain is complete only when its API, schema, permissions, audit/idempotency, migration, tests, OpenAPI, user workflow, reporting and recovery behavior are verified.

## 12. Scope exclusion

The supplied timer/countdown roadmap (cross-device timer state, Socket.io synchronization, PWA timer alerts and countdown audio) describes a separate productivity application. It is excluded from ARIMA ERP and must not introduce timer-specific APIs, dependencies or infrastructure. Reuse generic security/DevOps ideas only where they directly apply to ERP workflows.

## Related project record

See the [Notion canonical implementation specification and gap register](https://app.notion.com/p/428836a9d261819bb3cbd2ca07394209) for the reconciled audit and current external-system evidence.

## 2026-12-01 Rust domain implementation update

The existing PR branch now contains source implementations for tenant-scoped accounting and inventory API route families. Finance writes use tenant-scoped idempotency and audit records in the same transaction; journal creation locks and validates accounting periods and active accounts; posting remains protected by the existing PostgreSQL balancing/immutability triggers. Inventory writes use granular permission codes, idempotency/audit transactions, active warehouse/item checks and the existing stock triggers. Added database-backed tests for idempotency replay/conflict and concurrent stock issues, runtime-role/RLS catalog assertions, and an isolated PostgreSQL 18 dump/restore smoke.

These are implementation changes, not qualification evidence. The latest exact-head workflows 46561991879 and 46561993286 ended in startup_failure with zero jobs. No cargo fmt, Clippy, compile, Rust test, parity test, restore, or API contract result is available for this head. OIDC/JWKS signed-token/key-rotation integration tests and actual provider/tenant identity provisioning remain outstanding. PR stays Draft; no runtime cutover or deployment.

Authorization is now revalidated inside the same PostgreSQL transaction as each protected finance/inventory operation through authenticate_in_transaction and authorize_in_transaction. The initial standalone check is only an early rejection; the in-transaction check supplies the permission decision used for the operation. Exact-head compile and integration qualification are still pending.


At current head c74e8acde2817dc68cb56fed753f2832deeb1290, GitHub Actions check suites 125937485680, 125937493733 and 125937497921 all ended startup_failure with zero check runs. The Vercel commit status is a separate rate-limit failure, not a source test. No Rust build, tests, parity, or recovery evidence exists for this exact head.

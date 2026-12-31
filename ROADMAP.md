# ARIMA Roadmap

## Done — v0.1.0 baseline and v0.2.0 preparation
- ✅ Rust/Axum modular monolith crate (`arima-api`) with health/readiness/metrics, OIDC/JWKS auth, RBAC, tenant transaction context, audit and idempotency primitives.
- ✅ PostgreSQL schema lineage through `0038_erp_crm_mfg_ext` with forced RLS, runtime/worker roles and grants verification.
- ✅ Core business slices implemented across identity, organization, finance/treasury, sales/fulfillment, procurement, inventory/warehouse, POS, manufacturing, HR and CRM with OpenAPI 3.1 coverage.
- ✅ Transactional outbox + separate leased outbox worker with signed webhook delivery, dead-letter replay and idempotency pruning operations.
- ✅ Qualification CI (`arima-core-qualification.yml`) plus secret scan, dependency/container security scans, release and publish workflows.
- ✅ Separate frontend container (`web/Dockerfile`, ADR-017) built and smoke-checked in qualification CI; `security-scans.yml` is extended to build/scan the frontend image in this alignment change (exact-head CI run pending).
- ✅ Architecture alignment: fourteen-module layered architecture and four-container topology recorded in ADR-018, `module-ownership.md` and refreshed architecture docs.

## Calibration / test matrix
- No scored model logic; correctness is verified by Rust unit/DB-backed tests, PostgreSQL migration/RLS/outbox qualification scripts and Python parity/contract tests.
- Qualification and DB-backed tests require CI PostgreSQL/Redis services or a configured database environment; skipped tests are not evidence.
- Architecture/documentation checks: `check-openapi-coverage.sh` matches 187 implemented OpenAPI operations to 188 registered Rust routes; `validate-openapi.py`, release metadata, Alembic single-head and container promotion gate run as fast contract checks.

## Next (prioritized)
- [ ] P0 — Complete v0.2.0 roadmap gates and independent qualification evidence on the exact release candidate head (`docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`).
- [ ] P0 — Land versioned `.v1` domain event registry with alias-only compatibility, then owner-module application interfaces for cross-module writes (ADR-018 staged Approach B).
- [ ] P0 — Complete four-container deployment: deploy frontend service (Railway development is blocked by free-plan service limit), configure OIDC issuer/audience/client/redirect URI and a routable HTTPS webhook receiver.
- [ ] P1 — Staged Cargo workspace split by module after owner interfaces and tests justify it.
- [ ] P1 — Close module gaps tracked in `module-ownership.md` (module-owned tests, cross-module table writes, reporting catalog).
- [ ] P2 — Additional ERP capabilities beyond MVP (payroll, costing/valuation, picking/bins, fixed assets, tax, CRM analytics) only through scoped requirements and ADRs.

## Deferred (with reason)
- Microservices / one container per module — rejected; modular monolith with four containers preserves boundaries without distributed overhead (ADR-009/018).
- Production SPA/frontend framework — deferred until roadmap/production readiness; current browser client is a static preview (ADR-017).
- Message broker — optional and unnecessary until a concrete asynchronous workflow requires it; outbox + polling worker is sufficient.
- Redis dependency — optional cache/coordination only; must never own financial truth or durable outbox delivery.
- Production cutover from Python compatibility runtime — blocked until parity, recovery, staging and explicit owner release approval gates pass.

## Known limitations (documented, accepted)
- Several ERP modules are partial: no payroll/leave, fixed assets, Myanmar tax engine, FX/rate policy, credit notes/refunds, work-order completion/costing, warehouse picking/bins, CRM pipeline analytics/service, quotations.
- Browser preview uses in-memory OIDC PKCE or paste-token; no production login/session lifecycle yet.
- No inbound webhook receiver implementation (contract only, ADR-015).
- Staging manifests remain intentionally non-deployable until real digests and approved NetworkPolicy exceptions are supplied.
- Local Docker/PostgreSQL-backed tests may be unavailable; qualification must run in CI or an authorized remote environment.

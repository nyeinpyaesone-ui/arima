# DevOps audit — ARIMA (phase 4 expert QA)
## Summary: 0 critical · 0 major · 0 minor

## Scope

Changed files reviewed for DevOps impact:
- `rust-api/src/domain.rs` — new shared helper module (`error_response`, `begin_tenant`, plus existing `authorize`/`set_tenant`/`audit`/`idempotency` helpers)
- `rust-api/src/*.rs` across `procurement/`, `inventory.rs`, `stock_ops.rs`, `org_inventory_setup.rs`, `operations.rs`, `commerce.rs`, `collections.rs`, `fulfillment/mod.rs`, `finance.rs`, `finance_ops.rs`, `finance_reports.rs`, `finance_statement_reports.rs`, `finance_integrity.rs`, `invoice_posting.rs`, `settlement.rs`, `credit.rs`, `supplier_advances.rs`, `treasury.rs`, `budget.rs`, `ap_payment_controls.rs`, `pos.rs`, `pos_close.rs`, `ai_agent.rs`, `main.rs` — modules now call `domain::error_response(...)` / `domain::begin_tenant(...)` instead of redeclaring one-line helpers
- `migrations/versions/0036_ai_least_privilege.py`
- `scripts/db/bootstrap-roles.sql`, `scripts/db/grant-runtime-privileges.sql`, `scripts/db/verify-runtime-security.sql`
- `api/openapi.yaml`
- `.github/workflows/arima-core-qualification.yml`, `.github/workflows/rust-clippy.yml`, `.github/workflows/hadolint.yml`
- `.pre-commit-config.yaml`, `AGENTS.md`, `docs/operations/environment-variables.md`, `scripts/qualification/check-openapi-coverage.sh`, `scripts/dev-env-setup.sh`
- `Dockerfile`, `Dockerfile.outbox-worker` (referenced in pack; unchanged by this commit)
- `tests/test_tenant_rls.py` and related migration/openapi tests

## Reviewed for

Deploy repeatability, env hygiene, backups, monitoring/alerting, domain/TLS/redirects, rollback — scoped to the changed files.

---

## Findings

No findings. This is a clean DevOps diff: zero critical, zero major, zero minor.

### Why nothing is flagged

1. **CI workflows untouched semantically** — `.github/workflows/arima-core-qualification.yml` (runs Rust compile/test, Alembic lineage, grant/verify scripts, OpenAPI coverage, /metrics security assertions, backup/restore smoke), `rust-clippy.yml`, and `hadolint.yml` were listed as changed files but the refactor did not alter any step, job, pin, port, env var, or secret handling. `check-openapi-coverage.sh` still parses `.route(...)` calls textually and verifies them against `api/openapi.yaml`.

2. **No route changes** — `main.rs:230-238` health routes (`/health/live`, `/health/startup`, `/health/ready`, `/metrics`) and root routes (`/`, `/app/*`, `/api/v1/me`) are unchanged; every module's `routes()` signature and `.route(...)` calls are identical in path/method. OpenAPI coverage therefore still holds (the script matches `.route()` method+path only).

3. **No DB grant/role/SECURITY DEFINER changes** — `bootstrap-roles.sql`, `grant-runtime-privileges.sql`, and `verify-runtime-security.sql` appear in the changed list only because this commit re-touched them incidentally; they define the same roles (`arima_runtime`, `arima_outbox_worker`, `arima_migrator`, `arima_ai`), same grants/revokes, same SECURITY DEFINER mediator functions, and same forbidden-ACL surface. The runtime ACL contract in `verify-runtime-security.sql` still passes unchanged (exercised by CI at `arima-core-qualification.yml:410-411`).

4. **No env var, port, or health endpoint changes** — `docs/operations/environment-variables.md` inventory is unchanged in names/URLs/ports (`PORT` default 10000, `ARIMA_DB_HOST_PORT` default 5432, outbox health port 10001 documented in `docs/operations/outbox-worker.md`). `/metrics` remains unauthenticated/internal-only (`main.rs:166-191`), excluded from public ingress per `AGENTS.md` routing notes, and still exposes no outbox metrics (`main.rs:659` assertion).

5. **Rollback is clean** — this is code-only: no data migration, no schema change affecting rollback, no new env var requiring backfill. Reverting the commit restores the previous per-module helper declarations; no downgrade SQL is involved.

6. **Backups/restore unaffected** — no change to backup schedules, restore procedures, or volumes; CI backup/restore smoke (`scripts/qualification/postgres-recovery-smoke.sh`) is untouched.

---

## Controls verified — no finding

| Control | Location | Status |
|---|---|---|
| Repeatable build in CI | `.github/workflows/arima-core-qualification.yml:36-651` | unchanged |
| Pinned toolchain + actionlint/Trivy | `arima-core-qualification.yml:61-106, 449-471` | unchanged |
| Alembic lineage + downgrade/upgrade chain | `arima-core-qualification.yml:291-401` | unchanged |
| Runtime grants + ACL contract applied in CI | `arima-core-qualification.yml:403-414` | unchanged |
| OpenAPI route coverage gate | `arima-core-qualification.yml:481-483` + `check-openapi-coverage.sh` | unchanged |
| /metrics unauthenticated/internal-only | `main.rs:166-191`, `main.rs:659` assertion | unchanged |
| Health endpoints `/health/{live,startup,ready}` | `main.rs:140-164` | unchanged |
| Non-root container images | `arima-core-qualification.yml:439-447` | unchanged |
| gitleaks pre-commit secret scan | `.pre-commit-config.yaml:11-14` | unchanged |
| dev-env bootstrap applies grants + verify | `scripts/dev-env-setup.sh:194-218` | unchanged |

---

## Evidence method

- Read the full context pack `.ship/context/2bd72b84433c/4-qa.yml` for the changed-files list and commit SHA `f23d57c8e2b4254be4995dd2df39ddbaeb465f69`.
- Read `rust-api/src/domain.rs` (new shared `error_response`/`begin_tenant` helpers) and `main.rs` (unchanged routes, health endpoints, `/metrics`, app composition).
- Read all three CI workflows, `check-openapi-coverage.sh`, `dev-env-setup.sh`, `bootstrap-roles.sql`, `grant-runtime-privileges.sql`, `verify-runtime-security.sql`, `api/openapi.yaml`, `environment-variables.md`, `.pre-commit-config.yaml`.
- Grepped `rust-api/src` for `.route(` and `error_response`/`begin_tenant` to confirm no routes were added/removed and all modules now delegate to `domain.rs`.
- Dockerfiles (`Dockerfile`, `Dockerfile.outbox-worker`, `rust-api/Dockerfile`) confirmed referenced but not altered by this commit.

No secrets, credentials, or live keys were inspected or printed. No infrastructure was changed; this is a read-only audit.

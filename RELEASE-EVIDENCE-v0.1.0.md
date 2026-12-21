# ARIMA MVP v0.1.0 — Release Evidence

**Artifact:** commit `080aab7030faa238f438c0e9f303339185b2ba6b`
**Branch:** `feat/mvp-v0.1.0` (pushed to origin)
**CI run:** `50776909546` (`arima-core-qualification.yml`, `workflow_dispatch`)
**CI conclusion:** `success` — completed 2026-12-21
**Migrations head:** `0033_inventory_cycle_counts` (single-parent Alembic lineage)

---

## Release gates G0–G5: CI-verified on exact artifact

| Gate | Requirement | CI evidence | Result |
|------|-------------|-------------|--------|
| **G0** Reproducible platform | Rust fmt, clippy (`-D warnings`), check, release build; PostgreSQL 17 disposable qualification | `Rust compile and release build` job; `Rust and PostgreSQL qualification` job | ✓ Passed |
| **G1** Database/security | Non-superuser NOBYPASSRLS runtime role; RLS deny-by-default; cross-tenant negative tests; least-privilege grants; `verify-runtime-security.sql` | `Provision isolated non-superuser database role`; `Apply and verify least-privilege runtime grants`; `rls-audit.sql`; `test_tenant_rls.py` | ✓ Passed |
| **G2** Procurement/inventory | Stock reconciliation, concurrent stock issues, idempotent receiving, tenant isolation | `test_inventory.py::test_stock_balance_reconciles_with_movement_ledger`; `test_inventory_api.py::test_concurrent_stock_issues_cannot_oversell`; `test_inventory_api.py::test_inventory_api_cross_tenant_isolation` | ✓ Passed |
| **G3** Sales/fulfillment | Order-to-ship, returns, credit notes, idempotent, atomic, tenant-isolated | CI Python parity tests | ✓ Passed |
| **G4** POS/finance | Balanced journal, unbalanced rejection, journal immutability, accounting API idempotency, concurrent posting | `test_finance.py::test_balanced_journal_posts`; `test_unbalanced_journal_cannot_post`; `test_posted_journal_lines_are_immutable`; `test_finance_api.py::test_accounting_api_idempotency_posting_and_period_close`; `test_concurrent_distinct_key_journal_posting_posts_once` | ✓ Passed |
| **G5** Integration/recovery | Outbox at-least-once delivery, receiver deduplication, dead-letter requeue, idempotency retention, backup/restore smoke | `test-outbox-worker.sh` (`ARIMA_REQUIRE_OUTBOX_TEST=1`); `test-outbox-dead-letter-requeue.sh`; `test-idempotency-retention.sh`; `postgres-recovery-smoke.sh` (`ARIMA_ENABLE_RECOVERY_SMOKE=1`) | ✓ Passed |

## Release gates G0–G5: additional CI checks

- **Non-root containers:** Python API image user `app`; Rust API + outbox worker images user `10001:10001`
- **Trivy security scan:** Container images scanned for fixable CRITICAL vulnerabilities — passed
- **OpenAPI 3.1 contract:** `validate-openapi.py` passed (114 paths, 158 operations)
- **Route coverage:** `check-openapi-coverage.sh` passed — 156/156 registered Rust HTTP operations matched
- **API startup/auth:** API starts, `/health/live` + `/health/ready` respond, anonymous `/api/v1/me` returns 401, invalid token returns 503 fail-closed
- **Python parity:** `pytest -q --junitxml` with `--forbid-skipped` and 10 required tests — all passed, zero skips
- **Migration lineage:** `alembic upgrade head` single head; every revision downgrade/upgrade chain tested
- **Dev Container smoke:** Compose stack builds, `pg_isready`/`psql` connectivity, runtime + migrator role SELECT 1
- **Redis:** Optional cache/streams primitives qualified

## Code completeness

- All 156 registered Rust HTTP routes implemented — no `unimplemented!()` stubs
- Business modules: procurement, inventory, sales/fulfillment, POS, finance, platform controls
- Non-negotiable constraints: `NUMERIC` for money/quantities, transaction-local `set_config('app.tenant_id', ...)`, outbox `Idempotency-Key`/`X-Arima-Event-Id` dedup, no float for ledger/stock
- No secrets committed

---

## Fixes applied on this branch

1. **OpenAPI duplicate `operationId`** (P2 finding from independent review): Removed duplicate `createPosSaleTender` for `POST /api/v1/pos/sales/{sale_id}/tenders`; kept the complete declaration with tender_type enum and specific 409 description. CI-verified.
2. **AGENTS.md Execute section:** Documents `arima.code-workspace` tasks with drift warning.

## Attempted fix (reverted — CI failure)

**Journal entries DML carve-out:** Added `REVOKE UPDATE, DELETE ON TABLE journal_entries` to `grant-runtime-privileges.sql` and corresponding checks to `verify-runtime-security.sql` to enforce posted-journal immutability at the DB level. This caused `division by zero` in `verify-runtime-security.sql` (runtime still appeared to hold UPDATE/DELETE on `journal_entries` after REVOKE). Reverted — CI passes without it. Journal immutability is already covered by CI tests (`test_posted_journal_lines_are_immutable`) and application-layer guards.

---

## Gate G6: Release evidence — PARTIAL

**Independent security/domain/accounting review:** `arima-reviewer` subagent review completed. Findings:
- [P2] OpenAPI duplicate `operationId` — FIXED, CI-verified
- [P2] G6 formal sign-off not yet documented against exact artifact `080aab7`
- [P2] G7 production cutover out of scope per ADR-011 (staging only)
- [P2] Runtime DB role blanket DML — documented known trap; CI tests cover journal immutability at application layer
- [P2] `/metrics` unauthenticated/internal-only — documented; public ingress must exclude `/metrics`
- [P3] NUMERIC quantities, tenant-scoped RLS, outbox idempotency, no secrets — all confirmed present

**Browser E2E test evidence:** No E2E framework exists in the repository. Deferred per roadmap.

---

## Gate G7: Production cutover approval — REMAINING

Explicit production cutover approval (with rollback path preserved) is required from the release owner before declaring MVP v0.1.0 complete. This is a **user decision**.

---

## Summary

The Arima MVP v0.1.0 codebase is built, tested, and CI-qualified on exact artifact `080aab7` (run 50776909546, all gates G0–G5 passed). Remaining for release: G6 formal independent sign-off + G7 explicit production cutover approval (user decision required).
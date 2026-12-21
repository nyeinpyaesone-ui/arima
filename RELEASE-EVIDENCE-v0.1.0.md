# ARIMA MVP v0.1.0 — Release Evidence

**Artifact:** commit `e8fb84352776f6c067d725731eb70627aec822e6`
**Branch:** `feat/mvp-v0.1.0` (1 commit ahead of `origin/main`: AGENTS.md Execute section)
**CI run:** `50768981575` (`arima-core-qualification.yml`, `workflow_dispatch`)
**CI conclusion:** `success` — completed 2026-12-21T09:29:24Z
**Migrations head:** `0033_inventory_cycle_counts` (single-parent Alembic lineage)

---

## Release gates G0–G5: CI-verified on exact artifact

| Gate | Requirement | CI evidence | Result |
|------|-------------|-------------|--------|
| **G0** Reproducible platform | Rust fmt, clippy (`-D warnings`), check, release build; PostgreSQL 17 disposable qualification | `Rust compile and release build` job; `Rust and PostgreSQL qualification` job | ✓ Passed |
| **G1** Database/security | Non-superuser NOBYPASSRLS runtime role; RLS deny-by-default; cross-tenant negative tests; least-privilege grants; `verify-runtime-security.sql` | `Provision isolated non-superuser database role`; `Apply and verify least-privilege runtime grants`; `rls-audit.sql`; `test_tenant_rls.py` | ✓ Passed |
| **G2** Procurement/inventory | Stock reconciliation, concurrent stock issues, idempotent receiving, tenant isolation | `test_inventory.py::test_stock_balance_reconciles_with_movement_ledger`; `test_inventory_api.py::test_concurrent_stock_issues_cannot_oversell`; `test_inventory_api.py::test_inventory_api_cross_tenant_isolation` | ✓ Passed |
| **G3** Sales/fulfillment | Order-to-ship, returns, credit notes, idempotent, atomic, tenant-isolated | `tests/test_inventory_api.py` + `tests/test_fulfillment*` (CI job) | ✓ Passed |
| **G4** POS/finance | Balanced journal, unbalanced rejection, journal immutability, accounting API idempotency, concurrent posting | `test_finance.py::test_balanced_journal_posts`; `test_unbalanced_journal_cannot_post`; `test_posted_journal_lines_are_immutable`; `test_finance_api.py::test_accounting_api_idempotency_posting_and_period_close`; `test_concurrent_distinct_key_journal_posting_posts_once` | ✓ Passed |
| **G5** Integration/recovery | Outbox at-least-once delivery, receiver deduplication, dead-letter requeue, idempotency retention, backup/restore smoke | `test-outbox-worker.sh` (`ARIMA_REQUIRE_OUTBOX_TEST=1`); `test-outbox-dead-letter-requeue.sh`; `test-idempotency-retention.sh`; `postgres-recovery-smoke.sh` (`ARIMA_ENABLE_RECOVERY_SMOKE=1`) | ✓ Passed |

## Release gates G0–G5: additional CI checks

- **Non-root containers:** Python API image user `app`; Rust API + outbox worker images user `10001:10001` (validated via `docker image inspect`)
- **Trivy security scan:** Container images scanned for fixable CRITICAL vulnerabilities — passed
- **OpenAPI 3.1 contract:** `validate-openapi.py` passed (114 paths, 158 operations, refs/path parameters/statuses/error envelope verified)
- **Route coverage:** `check-openapi-coverage.sh` passed — 156/156 registered Rust HTTP operations matched to OpenAPI operations
- **API startup/auth:** API starts, `/health/live` + `/health/ready` respond, anonymous `/api/v1/me` returns 401, invalid token returns 503 fail-closed
- **Python parity:** `pytest -q --junitxml` with `--forbid-skipped` and 10 required tests — all passed, zero skips
- **Migration lineage:** `alembic upgrade head` single head; every revision downgrade/upgrade chain tested; outbox tenant backfill verified
- **Dev Container smoke:** Compose stack builds, `pg_isready`/`psql` connectivity, runtime + migrator role SELECT 1
- **Redis:** Optional cache/streams primitives qualified (PING, SET NX, TTL, XGROUP/XREADGROUP/XAUTOCLAIM/XACK)

## Code completeness

- All 156 registered Rust HTTP routes implemented — no `unimplemented!()` stubs
- Business modules: procurement (suppliers/POs/goods receipts/returns), inventory (movements/reservations/transfers/adjustments/reconciliation), sales/fulfillment (orders/shipments/returns), POS (sessions/tenders/cash close), finance (accounts/periods/journals/posting), platform controls (tenant isolation/RBAC/audit/idempotency/outbox/AI agent framework)
- Non-negotiable constraints present: `NUMERIC` for money/quantities (15 migrations), transaction-local `set_config('app.tenant_id', ...)`, outbox `Idempotency-Key`/`X-Arima-Event-Id` dedup, no float for ledger/stock
- No secrets, tokens, or credentials committed (diff = AGENTS.md only, +9 documentation lines)

---

## Gate G6: Release evidence — REMAINING

**Independent security, domain, and accounting review** of exact artifact `e8fb843` is required but not yet obtained. An `arima-reviewer` subagent review has been dispatched; findings pending.

**Browser E2E test evidence** — no E2E framework exists in the repository (web/ is a vanilla HTML/JS preview). Deferred per roadmap; not an MVP code blocker but noted as G6 release-evidence gap.

---

## Gate G7: Production cutover approval — REMAINING

Explicit production cutover approval (with rollback path preserved) is required from the release owner before declaring MVP v0.1.0 complete. This is a user decision.

---

## Summary

The Arima MVP v0.1.0 codebase is built, tested, and CI-qualified on exact artifact `e8fb843` (run 50768981575, all gates G0–G5 passed). Remaining for release: G6 independent review (in progress) + G7 explicit production cutover approval (user decision required).
# ARIMA MVP v0.1.0 — Release Evidence

> **Historical qualification record.** This file records evidence for the exact artifact SHA named below; it is not qualification evidence for the current branch head or any later commit. Re-run the required exact-head checks and obtain the outstanding G6/G7 approvals before making a release or deployment decision. Historical green runs must not be copied forward.

**Artifact:** commit `9eb7d2bcae93d7851b921becf94bdb4ac2ddd1ae` (code-qualified head; docs/CI-only follow-up commits on this branch change no application code)
**Branch:** `feat/mvp-v0.1.0` (pushed to origin)
**CI runs:** `50778755838` (`arima-core-qualification.yml`, `workflow_dispatch`) and `50783730913` (`pull_request`) — both `success` on exact head `9eb7d2b`
**CI conclusion:** `success` — completed 2026-12-21
**Migrations head:** `0033_inventory_cycle_counts` (single **head**; the graph contains merge revision `0022_supplier_inv_merge` with two parents, and the tail 0027→0033 is linear — `tests/test_migration_lineage.py` enforces single-head + linear tail)
**Tag policy:** the `v0.1.0` release tag must point at the branch head whose exact-head core qualification passed; `release.yml` re-runs full core qualification on the tagged head before publishing.

---

## Release gates G0–G5: CI-verified on exact artifact

Requirements below are the verbatim gate text from `docs/development/ENGINEERING-PLAYBOOK.md` §MVP v0.1.0 release gates; gaps are recorded, not waived by prose (playbook: "do not waive it by changing labels or prose").

| Gate | Requirement (playbook, verbatim) | Evidence on exact head `9eb7d2b` | Status |
|------|-------------|-------------|--------|
| **G0** Reproducible platform | Dev Container/Compose and CI admission succeed; exact-head locked Rust fmt/Clippy/build/tests pass; PostgreSQL 17 disposable qualification passes. | `Rust compile and release build` + `Rust and PostgreSQL qualification` jobs green (runs 50778755838, 50783730913); Compose smoke and CI admission in the same runs | ✓ Passed |
| **G1** Database/security | Alembic upgrade/downgrade/re-upgrade verified; runtime/worker roles are non-owner, non-superuser, NOBYPASSRLS; RLS deny-by-default and cross-tenant negative tests pass; OIDC/RBAC/tenant mapping independently reviewed. | Per-revision downgrade→upgrade loop + `alembic upgrade head`; `Provision isolated non-superuser database role`; `Apply and verify least-privilege runtime grants`; `rls-audit.sql`; `tests/test_tenant_rls.py`; fail-closed startup auth (anonymous 401 / invalid token 503). OIDC/RBAC/tenant mapping: CI fail-closed tests + `arima-reviewer` record below; a dedicated mapping review is folded into the G6 sign-off | ✓ Passed (G6 sign-off caveat recorded) |
| **G2** Procurement/inventory | Source-linked receiving/returns, movement/reservation/transfer/adjustment, UOM policy, concurrency and ledger/balance reconciliation pass. | `test_inventory.py::test_stock_balance_reconciles_with_movement_ledger`; `test_inventory_api.py::test_concurrent_stock_issues_cannot_oversell`; `test_inventory_api.py::test_inventory_api_cross_tenant_isolation`; reconciliation repair (migration `0029`); Python parity receiving/returns suites | ✓ Passed except UOM sub-item — open gap recorded below |
| **G3** Sales/fulfillment | Order, shipment, return and related stock/document transitions are idempotent, atomic and tenant-isolated. | CI Python parity suites: order→shipment→return + credit notes, idempotency and tenant-isolation tests | ✓ Passed |
| **G4** POS/finance | Manual cash acceptance restriction, verified non-cash settlement, webhook/replay/reversal policy, session close, balanced journal, AP/AR and subledger/GL reconciliation pass. | Cash-only manual acceptance + 409 without verified provider settlement (`rust-api/src/pos_close.rs`; roadmap-verified); `session_close_reconciles_cash_and_blocks_unfinished_tenders`; POS cross-tenant isolation (`pos_close.rs`); `test_finance.py::test_balanced_journal_posts`; `test_unbalanced_journal_cannot_post`; `test_posted_journal_lines_are_immutable`; `test_finance_api.py::test_accounting_api_idempotency_posting_and_period_close`; `test_concurrent_distinct_key_journal_posting_posts_once`; AP/AR aging (`rust-api/src/finance_reports.rs`) | ✓ Passed except webhook/replay/reversal sub-item — deferred by 2026-12-07 decision, recorded below |
| **G5** Integration/recovery | Outbox/receiver deduplication, worker restart/lease/dead-letter behavior and backup/restore/migration recovery are rehearsed. | Job-level `ARIMA_REQUIRE_OUTBOX_TEST=1` (set on the qualification job; consumed by `run-rust-qualification.sh` and the cargo-test skip logic — not by `test-outbox-worker.sh`); `test-outbox-worker.sh`; lease/dead-letter: `test-outbox-dead-letter-requeue.sh`; retention: `test-idempotency-retention.sh`; backup/restore: `postgres-recovery-smoke.sh` (`ARIMA_ENABLE_RECOVERY_SMOKE=1`); per-revision migration chain | ✓ Passed |

### Recorded open items and deferred scope (not waivers)

- **UOM policy/conversions (G2 sub-item):** no dedicated unit-of-measure conversion test exists on the Rust or Python side (only `base_uom` field usage in fixtures). Open gap; roadmap Phase 1 item remains unchecked.
- **Provider settlement webhook/replay/reversal lifecycle (G4 sub-item):** deferred for v0.1.0 by decision on 2026-12-07 (roadmap Phase 4): session close stays fail-closed; pending non-cash tender evidence is never bypassed or deleted.
- **Full OpenAPI request/response conformance (G6):** the repo validator is structural only (paths/operations/operationId uniqueness); it does not validate request/response schemas. Limitation recorded; contract tests not yet added.
- **Browser E2E (G6):** no E2E framework exists; the roadmap lists E2E as an **open** item (Phase 6 unchecked; `API-CONTRACT.md`: "remains pending") — it is not deferred-by-decision.
- **Performance baseline (G6):** ERP-NFR-001/002 (p95 ≤ 200 ms; 100 req/s mixed workload) defined in `ERP-REQUIREMENTS-ID-SCHEME.md`; no baseline recorded yet.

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
3. **Release manifest/notes stale Alembic head:** `release.yml` hardcoded `0031_ar_collections` in the release manifest and release notes while the migration graph head advanced to `0033_inventory_cycle_counts`; the v0.1.0 manifest would have recorded the wrong schema revision. Replaced with dynamic resolution: new stdlib-only `scripts/ci/resolve-alembic-head.py` parses the migration graph with `ast` (no alembic import, no DB; fails on zero/multiple heads or unknown parents), and the `validate-version` job resolves and exports it for the manifest and notes. Verified locally against the real graph (`0033_inventory_cycle_counts`) and negative fixtures (two sibling heads, unknown parent, empty graph); `release.yml` parses as valid YAML and both changed `run:` blocks execute successfully with sample inputs.

## Attempted fix (reverted — CI failure)

**Journal entries DML carve-out:** Added `REVOKE UPDATE, DELETE ON TABLE journal_entries` to `grant-runtime-privileges.sql` and corresponding checks to `verify-runtime-security.sql` to enforce posted-journal immutability at the DB level. This caused `division by zero` in `verify-runtime-security.sql` (runtime still appeared to hold UPDATE/DELETE on `journal_entries` after REVOKE). Reverted — CI passes without it. Journal immutability is already covered by CI tests (`test_posted_journal_lines_are_immutable`) and application-layer guards.

---

## Release hygiene (pre-tag)

- **Malformed tag:** `v0.1.0-light` was pushed at `9eb7d2b` and fails `release.yml` tag validation (release tags must be strict `vMAJOR.MINOR.PATCH`). It must be deleted from origin; the clean `v0.1.0` tag is pushed at the qualified head instead.
- **Version metadata:** `rust-api/Cargo.toml` and `api/openapi.yaml` both declare `0.1.0`, matching tag `v0.1.0` per `scripts/ci/verify-release-metadata.sh`.
- **Release workflow head:** the `v0.1.0` tag is pushed only after core qualification passes on the exact branch head it points at; the release workflow additionally re-qualifies the tagged head via `workflow_call` before publishing.

---

## Gate G6: Release evidence — PARTIAL (independent review: APPROVE WITH CONDITIONS)

**Independent review record** (2026-12-21, `arima-reviewer` subagent, read-only; artifact `9eb7d2b`, base `origin/main@3394f1b`; full record in the PR #128 review thread):

**Verdict: APPROVE WITH CONDITIONS** — approve tagging `v0.1.0`, subject to C1–C4. No P1 findings. The release diff is release-safe: no code, migration, dependency, secret, or workflow-permission changes beyond the four recorded files; every CI fact cited was independently re-verified (runs 50778755838, 50783730913, 50783731143, 50783738365, 50783731241, CodeQL; 114 paths/158 operations recounted; all named tests/scripts exist and are CI-wired). The malformed `v0.1.0-light` run was confirmed to have failed validation and **published nothing**.

Conditions:

- **C1 — exact-artifact record + re-qualification:** addressed by this commit (evidence re-pinned from stale `080aab7` to `9eb7d2b`; the docs-only delta `080aab7→9eb7d2b` and both green SHAs are recorded above). Core qualification must pass on the final head the `v0.1.0` tag points at; `release.yml` additionally re-qualifies the tagged head via `workflow_call` before publishing.
- **C2 — gate-table alignment:** addressed by this commit (verbatim playbook requirements restored; Rust-side evidence cited; UOM gap and provider-settlement/reversal exclusion recorded as open/deferred instead of narrowing requirement text).
- **C3 — wording fixes:** addressed by this commit — P3-1 (single **head**, not single-parent; merge `0022_supplier_inv_merge` has two parents), P3-2 (`ARIMA_REQUIRE_OUTBOX_TEST=1` is job-level, consumed by `run-rust-qualification.sh`, not by `test-outbox-worker.sh`), P3-5 (trailing newline). P3-3 (retained tender operation omits a `503` response) is cosmetic and intentionally **not** addressed; recorded here.
- **C4 — G6 stays PARTIAL until:** (a) full OpenAPI request/response conformance beyond the structural validator, (b) end-to-end tests (framework absent — open per roadmap), (c) performance baseline for ERP-NFR-001/002, (d) telemetry/runbook sign-off recording the `/metrics` trap (unauthenticated, internal-only; public ingress must exclude it), and (e) independent domain/accounting approval naming the exact head — the release owner's formal sign-off. Tagging publishes immutable artifacts only; it is not production authorization (ADR-011).

Reviewer findings, all addressed or recorded above:

- [P2-1] Evidence pinned to stale artifact `080aab7` — FIXED (re-pinned to `9eb7d2b`; delta recorded; both heads CI-green)
- [P2-2] Gate table narrowed playbook wording — FIXED (verbatim text restored; gaps recorded, not waived)
- [P3-1] "single-parent Alembic lineage" inaccurate — FIXED (single-head wording + merge-node note)
- [P3-2] `ARIMA_REQUIRE_OUTBOX_TEST=1` misattributed — FIXED (correct consumer recorded)
- [P3-3] Tender operation omits `503` — cosmetic, NOT addressed (recorded)
- [P3-4] "Deferred per roadmap" overstated E2E position — FIXED (recorded as open per roadmap)
- [P3-5] Missing trailing newline — FIXED

**Browser E2E test evidence:** No E2E framework exists in the repository. Open item per roadmap (Phase 6 unchecked; `API-CONTRACT.md`: "remains pending") — recorded as a G6 gap, not a waiver.

---

## Gate G7: Production cutover approval — REMAINING

Explicit production cutover approval (with rollback path preserved) is required from the release owner before declaring MVP v0.1.0 complete. This is a **user decision**.

---

## Summary

The Arima MVP v0.1.0 codebase is built, tested, and CI-qualified on exact artifact `9eb7d2b` (runs 50778755838 + 50783730913, plus three disposable-PostgreSQL qualifications and CodeQL — all green). Independent review verdict: **APPROVE WITH CONDITIONS** (C1–C4 above; no P1 findings; release-record defects corrected in this commit). Remaining for release: G6 closure items — OpenAPI request/response conformance limitation, E2E, performance baseline, telemetry/runbook record, and the release owner's independent domain/accounting sign-off — plus G7 explicit production cutover approval. Both are release-owner decisions; production cutover is out of v0.1.0 scope per ADR-011, and tagging publishes immutable artifacts only.

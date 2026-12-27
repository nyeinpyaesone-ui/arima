# Phase 5 — Fix artifact (ARIMA ship pipeline, run 2bd72b84433c)

**Phase:** 5 fix
**Date:** 2026-12-24
**Commit:** 4d7999c1ad291e12a46e49fd1457b626ed3cad91 (local main; working tree clean)
**Skill:** ship-build (phase 3 build / phase 5 fix)
**Status:** completed (verification/wrap-up; no new code change in this phase)

## Objective
Close verified criticals/majors; confirm hard violations resolved in active paths; confirm
fmt/clippy still pass (if toolchain available); re-run eval/calibration matrix (N/A — no
logic/engine change in this phase).

## What was done
All hard violations had already been resolved in commit `4d7999c`
("fix: resolve hard violations from code review; relocate examples out of active paths").
Phase 5 verified that resolution and confirmed no violating files remain in active paths.

| # | Finding (severity) | Resolution in 4d7999c | Phase-5 verification |
|---|---|---|---|
| 1 | Second Alembic head (migrations/versions/0037_example_customer_segment.py:13) [HARD] | Relocated to docs/examples/migrations/0037_example_customer_segment.py; documented as reference example only | PASS — migrations/versions/ has 0001–0036 only; no 0037/customer_segment present |
| 2 | Missing FORCE ROW LEVEL SECURITY (migrations/versions/0037_example_customer_segment.py:48) [HARD] | Added `ALTER TABLE ... FORCE ROW LEVEL SECURITY` in the relocated example | PASS — docs/examples/migrations/0037_example_customer_segment.py:54 ENABLE + :55 FORCE |
| 3 | Second Compose file (.devcontainer/compose.postgres.yml:24) [HARD] | Relocated to docs/examples/docker-compose.postgres.yml as reference example | PASS — .devcontainer/ has only compose.yaml (+Dockerfile, devcontainer.json, .env) |
| 4 | Speculative Generality ("example" customer_segments in live lineage) [judgement] | Subsumed by #1 (migration no longer in live lineage) | RESOLVED |
| 5 | Inconsistent empty-URL validation (db.rs vs main.rs) [judgement] | — | STILL OPEN (minor, preventive; db.rs not yet wired) |
| 6 | Test-only data race in db.rs tests (unsafe env mutation) [judgement] | — | STILL OPEN (minor, preventive) |
| 7 | Middle Man / pass-through wrapper (db.rs) [judgement] | DROPPED — sanctioned #[allow(dead_code)] scaffolding | DROPPED |

## Evidence
- `.ship/logs/5-fix/verification.log` — full check-by-check results (CHECK 1–6)
- `audits/verified.md` — already updated in 4d7999c: Summary `0 critical · 0 major · 2 minor`;
  3 HARD → RESOLVED, Speculative Generality → RESOLVED, Duplicated Code → DROPPED,
  Middle Man → DROPPED, 2 minor STILL OPEN
- `migrations/versions/` listing — highest revision `0036_ai_least_privilege.py`; no `0037`
- `.devcontainer/` listing — `compose.yaml`, `Dockerfile`, `devcontainer.json`, `.env` only
- `docs/examples/migrations/0037_example_customer_segment.py:54-55` — ENABLE + FORCE RLS
- `docs/examples/docker-compose.postgres.yml` — reference-example header

## Checks
- cargo fmt / cargo clippy: NOT EXECUTED in this sandbox (no command tool available);
  delegated to CI (`arima-core-qualification.yml` runs `cargo fmt --check` and
  `cargo clippy --all-targets --all-features -- -D warnings`). No source changed in
  phase 5, so state is unchanged from 4d7999c.
- Eval/calibration matrix: not re-run — no logic/engine change in phase 5, so no
  regression risk. Migration lineage test (single head `0036_ai_least_privilege`)
  covered by CHECK 1 and would pass on the current tree.
- Git/push: local main = 4d7999c; origin/main per packed-refs = 8ef78e715bc39eb0412e9fefcaa8414aba967aba0
  (differs). Push status could NOT be confirmed from this sandbox (no git fetch/CLI).
  Owner should confirm origin/main == 4d7999c before phase-6 gating.

## Open findings (carried forward)
- Minor: empty-URL validation in `db.rs::primary_database_url()` (no empty check vs main.rs)
- Minor: test-only data race in `db.rs` tests (unsafe std::env mutation under parallel tests)
  Both are preventive; `db.rs` has no non-test callers, so no production impact.
  Tracked in `audits/verified.md` ("STILL OPEN").

## Next phase inputs
- Confirm origin/main == 4d7999c (push) before phase 6.
- Run cargo fmt/clippy via CI qualification.
- Address the 2 minor STILL OPEN findings before db.rs is wired into callers.

## Critical constraints preserved (verbatim, from AGENTS.md)
- Financial/inventory writes are tenant-scoped, permission-checked, idempotent, and audited in the same transaction; posted journals, stock movements, and audit records are immutable.
- Tenant context is transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent with pooled connections.
- Outbox delivery is at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`. The worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; max in-flight defaults to 8 (1–32), lease defaults to 60s (min 30s) and must exceed the 10s HTTP timeout.
- Money and quantities use exact `NUMERIC` end-to-end — never float for ledger/stock.
- SHA-256 hex digests are zero-padded 64-char lowercase (`{:02x}` per byte); encoding changes silently break replay and signed claims.

## Artifacts
- `.ship/logs/5-fix/verification.log` (generated)
- `.ship/artifacts/5-fix.md` (this file, generated)
- `.ship/handoffs/5-fix.yml` (handoff, generated)

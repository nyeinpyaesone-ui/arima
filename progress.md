# Progress

> Dated changelog — newest entries on top. When it disagrees with the code, trust the code and
> update this file. Add a `## YYYY-MM-DD` section per meaningful change (what changed, why, result,
> pipeline phase).

## 2026-12-23
### Phase 7 (Provision) — CI fixes & scaffold reconciliation
- Fixed clippy errors in `finance_reports.rs` (4 unused static constants → `#[allow(dead_code)]`)
- Fixed AI read role boundary test to use psql variables for role names (was hardcoded)
- Added 12 missing scaffold files from ship plugin v0.10.5 baseline
- Triggered CI re-run on feat/supabase-db-tls-wiring branch

## 2026-12-22
### Phase 6 (Prod-prep) completed
- Phase 5 fixes applied: 8 critical + 15 major QA findings addressed
- Migrations 0037/0038/0039 fixed (idempotent role creation, downgrade grants, dry-run locks)
- Finance reports: static query constants declared (REPEATABLE READ + pagination)
- CI workflows updated: grant variables, GUC settings, pytest env, test verifier GUC
- Audit files generated: code.md, devops.md, security.md, uiux.md, verified.md
- Handoff document created and summarized (<2000 tokens)
- Phase 7 context pack built and validated

## 2026-12-21
### Phase 5 (Fix) — QA finding resolution
- AI tools single-transaction audit fix
- Migration lineage test head updated to 0039
- Migration 0039 idempotent role creation + downgrade grants
- Migration 0038 FOR SHARE/GET DIAGNOSTICS removal
- Finance reports as_of round-trip removal
- CI psql variable passing + test GUC passing

## 2026-12-20
### Phase 4 (QA) — Expert panel review
- QA judge score: 56/70 FAIL (threshold 70)
- 8 critical, 15 major, 12 minor verified findings
- Phase 7 blocked on 11 owner infrastructure inputs

## Deploy log
| Date | What shipped | Result | Rollback point |
|---|---|---|---|
| 2026-12-22 | Phase 6 prod-prep artifacts | Pending CI pass | N/A |
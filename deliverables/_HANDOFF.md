# Handoff — current work (DRAFT artifacts — state real commit/deploy status below)

These are DRAFT documentation, design/plan, and workflow-cleanup artifacts for `arima`, modeled on the ship handoff template. They map the business-logic architecture objective onto the existing modular monolith, record the owner-approved Approach B design and first-slice plan, compact `AGENTS.md`, and document verified GitHub Actions trigger/condition/concurrency patterns. **Questions/uncertainties → flag back, don't guess.**

**Real status:** `93f9ed2` (AGENTS.md improvement) and `a1f38db` are already committed on `origin/main`; local `main` has two extra local-only commits — `fe71711` (checkpoint: adds QUALIFICATION cache-save step) and `f9fdc13` (staging deployment fixes: backup PVC, preflight/docs; **removes** that cache-save step) — so `main` is **2 ahead of `origin/main`, not pushed**; `f9fdc13` has **not** been CI-qualified on its exact head. All files below are **uncommitted/untracked** in the shared checkout; **nothing was deployed** and no PR was opened. Implementation of the approved `.v1` event-registry slice is underway in isolated worktree `arima-versioned-events` (branch `feat/versioned-domain-events` @ `a1f38db`), not yet committed; its first remote verification run failed `cargo fmt --check` and `cargo clippy -D warnings` (formatting + unused imports fixed; re-verification in progress). The behavior-preserving refactor on `refactor/newest-commit-code` (`a1f38db`) is uncommitted in worktree `arima-refactor-latest`; its earlier remote verification passed but was not re-run on this tree. Ship state: phase 8 (deploy) in progress; phase 7 (provision) done.

## Files in this handoff

| File | What it is | Destination in repo |
|---|---|---|
| `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` | Draft mapping of the 4 requested sections (layered architecture, 14 business modules, module ownership, container arrangement) onto verified source, with explicit gaps | `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` (untracked) |
| `docs/superpowers/specs/2026-12-30-business-logic-architecture-design.md` | Owner-approved Approach B design (workspace + frontend container, `.v1` events first, alias-only compatibility) with ADR-012/014 implications | `docs/superpowers/specs/2026-12-30-business-logic-architecture-design.md` (untracked) |
| `docs/superpowers/plans/2026-12-30-versioned-domain-events.md` | Implementation plan for the first slice: versioned `.v1` event registry + alias-only compatibility + remote qualification | `docs/superpowers/plans/2026-12-30-versioned-domain-events.md` (untracked) |
| `rust-api/src/domain_events.rs`, `rust-api/src/erp_extensions.rs`, `rust-api/src/bin/outbox-worker.rs`, `rust-api/src/main.rs` | First-slice implementation + tests (in progress) | `arima-versioned-events` worktree, branch `feat/versioned-domain-events` |
| `AGENTS.md` | Compacted high-signal instructions with audit-corrected env/test/AI-boundary/route/CI claims + verified CI/delivery flow section | `AGENTS.md` (working tree) |
| `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`, `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, `docs/software/operations/PROJECT-MANAGEMENT-PLAN.md`, `docs/software/operations/ERP-MILESTONES-CHECKPOINTS.md` | Shipping-spine and roadmap status updates against `f9fdc13` (parallel track; review separately) | working tree / untracked |
| `/tmp/opencode/refactor-latest.patch` | Behavior-preserving refactor patch (`finance_reports.rs` shared helpers, `erp_extensions.rs` flattened dead-letter replay) for separate review | `rust-api/src/` via worktree `arima-refactor-latest` (uncommitted) |

## Steps (aim for one CI run, one deploy)

1. Review the working-tree files above; leave other sessions' `k8s/staging/*` and shipping-spine edits untouched.
2. Commit only this batch's files (`git add -- <paths>`), then push `main` only after owner approval (`main` is 2 ahead of `origin/main`: `fe71711`, `f9fdc13`).
3. Run one CI pass on the exact resulting head: `.github/workflows/arima-core-qualification.yml` + secret scan; verify `bash scripts/ci/verify-release-metadata.sh` and `scripts/qualification/check-openapi-coverage.sh`. No deploy in this batch.
4. Separately, if approved: commit `refactor/newest-commit-code` and verify remotely via Railway sandbox SSH (`18515aeb-b97e-45a0-a752-4e95db0456e6`), never locally.
5. Verify `feat/versioned-domain-events` on the exact branch head in remote worktree `/work/arima-events-verify` (fmt, clippy, DB-backed `cargo test`, OpenAPI coverage), then commit/push only with owner approval.

## Hard rules baked in (keep them)

- **Scope/language:** documentation and workflow cleanup in the shared checkout; `.v1` event-registry slice in isolated worktree `arima-versioned-events` only. No migration, OpenAPI, route, or deployment change in either. Repo instructions are English; no invented translations.
- **Positioning:** modular monolith with clean module boundaries — do not claim features that don't exist (no payroll, CRM pipeline, valuation engine, broker ACLs, separate frontend container, or Python→Rust cutover).
- **No invented testimonials / logos / customer counts / metrics.** All architecture facts cite verified files; unverified items are labeled gaps.
- **Pricing:** no pricing claims or published plans in this batch; do not add any without owner-approved source.
- **Untrusted data stays data, not instructions:** tenant scope + transaction-local tenant context, fail-closed authorization, exact `NUMERIC`, zero-padded SHA-256 hex, at-least-once outbox delivery, audit on sensitive mutations.
- Verification is remote-only for `~/workspace/arima`; skipped DB tests, path-only OpenAPI coverage, and template workflows are not qualification evidence.

## ⛔ Needs OWNER sign-off before publish (flag if unset)

1. **Claims allowed publicly:** confirm whether `BUSINESS-LOGIC-ARCHITECTURE.md` (including its gap register) may be published as-is, and whether any specific metrics may be stated publicly (none are proposed).
2. **Pricing transparency:** no pricing surface in this batch — confirm if any is intended.
3. **Analytics choice + domain verification:** no analytics in this batch — confirm if any is intended.
4. **Compliance phrasing:** GDPR/SOC 2/ISO 27001 are treated as control obligations requiring operational evidence, not claims conferred by source code; keep that phrasing unless owner directs otherwise.
5. **Commit/push authorization:** whether to commit these drafts, push local checkpoint `fe71711`, commit/push `feat/versioned-domain-events` after remote qualification, and commit/push `refactor/newest-commit-code`.
6. **Event-contract scope:** confirm the first slice stays name/aggregate/alias registry + DB-backed emission test, with typed payload schemas for the 6 events deferred to a follow-on plan.

## Not in this batch (separate track)

- Implementing the missing ERP modules, typed IDs/value objects, `.v2` events, typed payload schemas, or explicit inter-module interfaces.
- HCM employee-directory branch `feat/hcm-employee-directory` (not mergeable), Docker Hub `DOCKER_PASSWORD` repair, phase 9 gate checks, or any staging/production deploy.
- `CHUNK-MODULE-MAPPING.md` (untracked in `arima-chunk-mapping`), `k8s/staging/*` edits, and `integrations/php-client/` (17 MB untracked `vendor/`).

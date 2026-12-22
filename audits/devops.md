# DevOps audit — arima
## Summary: 0 critical · 0 major · 3 minor

Scope: branch `fix/issue-112-ai-db-least-privilege`, focusing on CI/workflow hygiene, DB least-privilege grant/verify scripts, secret-scan backstop, ship state/baseline, AGENTS.md CI/git discipline, and the production runbook migration-head reference.

### CI/workflow hygiene verification (all pass)
- `actions/*` steps pinned to commit SHAs with version comments — `.github/workflows/arima-core-qualification.yml:45,50,70,131,181,186,237,451,622` (and sibling workflows use identical SHA pins).
- No `pull_request_target` anywhere in `.github/workflows/` (grep: no matches).
- No `${{ }}` expression interpolation inside `run:` shell bodies — secrets are passed via `env:` and consumed as shell variables (e.g. `arima-core-qualification.yml:170-177, 201-233`).
- `opencode.json:16-17` — `git push *` and `gh workflow run *` require **ask**; `opencode.json:21` — `cargo publish *` is **deny**. AGENTS.md:61 mirrors this. No `cargo publish` appears in any workflow (grep: no matches).
- Service images pinned to `@sha256:` digests (postgres `arima-core-qualification.yml:145`, redis `:158`, kubeconform `:131`).
- Alembic migration head `0036_ai_least_privilege` exists at `migrations/versions/0036_ai_least_privilege.py:3,11`; CI resolves head dynamically rather than hardcoding (`arima-core-qualification.yml:306-312`); runbook `docs/operations/production-runbook.md:35` and AGENTS.md:12 agree.

### DB least-privilege (grant/verify) verification (passes)
- `scripts/db/grant-runtime-privileges.sql:46-53` — AI role `arima_ai`: REVOKE ALL on tables/sequences/functions, then SELECT only on `suppliers(id, code, name, is_active)`.
- `scripts/db/verify-runtime-security.sql:787-831` — AI role attributes (NOSUPERUSER, NOBYPASSRLS, NOINHERIT, etc.) and zero access to financial/inventory/audit/outbox tables or outbox functions.
- CI creates the AI role in the provisioning step (`arima-core-qualification.yml:207, 224-227`) and runs both grant and verify scripts (`:411-412`) after migrations.

---

### [MINOR] Dead/unused CI environment variable `ARIMA_DB_AI_PASSWORD`
- Area: ci
- Gap: `.github/workflows/arima-core-qualification.yml:175` sets `ARIMA_DB_AI_PASSWORD` at the `rust-core-qualification` job level, but the variable is never referenced in any `run:` or `env:` block. The database provisioning step (lines 201-233) uses a differently named step-scoped variable `AI_PASSWORD` (line 207) to create the `arima_ai` role. The job-level `ARIMA_DB_AI_PASSWORD` holds the identical value but is dead configuration.
- Consequence: Operators reading the job env block may assume `ARIMA_DB_AI_PASSWORD` wires the AI role password into provisioning; if someone updates one and not the other, the divergence is silent and misleading. No functional break, but configuration drift risk.
- Fix: Remove `ARIMA_DB_AI_PASSWORD` from the job `env:` block (line 175), or wire it into the provisioning step by replacing `AI_PASSWORD` with `ARIMA_DB_AI_PASSWORD` (line 207) and updating the `--set ai_password="$AI_PASSWORD"` reference accordingly.

### [MINOR] AGENTS.md falsely states no `.pre-commit-config.yaml` exists
- Area: ci / documentation
- Gap: `AGENTS.md:63` states "There is no `.pre-commit-config.yaml` and no `.git/hooks/pre-commit`; commits proceed without a pre-commit hook." The file `.pre-commit-config.yaml` exists at repo root (gitleaks `rev: v8.30.1`, lines 11-13) and is byte-identical to `.ship/baseline/0.10.5/.pre-commit-config.yaml`. It is client-side only (requires `pre-commit install`, skippable via `--no-verify`).
- Consequence: Contributors following AGENTS.md are misled about the secret-scan backstop; they may skip installing the pre-commit hook, and the discrepancy undermines trust in the documented CI/git discipline.
- Fix: Update `AGENTS.md:63` to acknowledge `.pre-commit-config.yaml` exists (gitleaks v8.30.1) but is client-side and requires `pre-commit install`, and that CI has no enforced server-side secret scan (see next finding).

### [MINOR] No server-side secret-scanning backstop in CI (documented owner gap)
- Area: security / ci
- Gap: No `gitleaks`, `secret-scan`, or equivalent job exists in any workflow under `.github/workflows/` (confirmed by production-runbook.md:23 and :87). `.pre-commit-config.yaml` is present but client-side only and bypassable with `git commit --no-verify`.
- Consequence: A committed secret (DB credential, API token, private key) has no automated server-side detection before merge; exposure is only discovered reactively. This is the runbook's highest-priority open gap (production-runbook.md:87).
- Fix: Add a gitleaks/secret-scanning job to CI (e.g. in `arima-core-qualification.yml` or a dedicated workflow), scanning commit history rather than just the staged diff, and enforce it via required branch protection (repository setting, per production-runbook.md:24).

## Counts
- Critical: 0
- Major: 0
- Minor: 3

## Ship state / baseline notes (no findings)
- `.ship/state.yml:12-17` — `template_provenance.plugin_version: 0.10.5`, `baseline_dir: .ship/baseline/0.10.5`. Baseline snapshot `.ship/baseline/0.10.5/` contains `.pre-commit-config.yaml` (identical to working copy) and `context-policy.yml`; no drift detected against the scaffolded template.
- `docs/operations/production-runbook.md:35` — migration head `0036_ai_least_privilege` matches AGENTS.md:12 and the actual migration file; CI validates head dynamically.
- `production-runbook.md:13` — production runtime of record remains the Python service on Railway; Rust production cutover excluded by ADR-011; `v0.1.0` tag push blocked server-side (GH013).

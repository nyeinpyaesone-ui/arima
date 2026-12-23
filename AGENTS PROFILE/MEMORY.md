# MEMORY — ARIMA Agent Memory

Append-only durable state. Repo facts/how-it-works live in [`../AGENTS.md`](../AGENTS.md). **Names only for env vars; never values/secrets.**

**Last verified:** 2026-12-23 — static inspection only; no local tests/builds/Docker/qualification.

## 1. Verified snapshot

| Fact | Value |
|---|---|
| Branch / HEAD | `fix/devops-audit-remediation` @ `0cc77c8`; tracks origin branch at same commit |
| Drift vs `origin/main` | 6 ahead / 0 behind (`a9d0ae8`, `0cbbbbb`, `6eea775`, `cd05c06`, `9fe4093`, `0cc77c8`) |
| PRs | Open PR #145 → `main`; 7 open total (+ #137, #136, #135, #134, #133 Dependabot, #122 `ci/publisher-matrix`) |
| Worktree | **Dirty:** 58 tracked M/D (21 D + 37 M) + 8 untracked status entries: `AGENTS PROFILE/` (8 files) + 7 files (`.github/workflows/redis-qualification.yml`, `audits/code.md`, `audits/verified.md`, `docs/operations/redis-best-practices.md`, `progress.md`, `scripts/qualification/redis-cache-qualification.sh`, `scripts/qualification/redis-container-smoke.sh`). Preserve all |
| Repo | 263 tracked files; 1188 commits |
| Alembic head | `0036_ai_least_privilege.py` |
| Toolchains (static) | Rust `1.100.1` (`rustfmt`, `clippy`), `arima-api` edition 2024 bin-only; Python `.python-version` 3.12.16, `requires-python >=3.12` |
| Devcontainer | Compose services `app-1`/`app-2`/`nginx`/`db`; opt-in `outbox`, `redis` profiles; volume `arima-postgres-data`; workspace `/workspaces/arima`; details in [TOOLS.md](TOOLS.md) |
| Ignored env gap | `.devcontainer/.env` (mode 600, ignored, 23 keys) lacks `ARIMA_DB_AI_USER`, `ARIMA_DB_AI_PASSWORD`, `ARIMA_DB_AI_URL` (also OIDC `JWKS_URL`/`CLIENT_ID`, LLM `API_KEY`); host backfill adds AI user/password only, not `.env` URL; in-container setup fails closed on empty AI password. Compose sets no `ARIMA_DB_AI_URL` for API (CODE-MAJ-1) |
| Ship state | `.ship/state.yml`: run `2bd72b84433c`, `current_phase: 6`, `last_completed_phase: 4`; QA phase-4 **82/100 PASS** (threshold 70), 0 critical / 2 major / 4 minor |
| Open verified findings | **CODE-MAJ-1** (`ARIMA_DB_AI_URL` unwired), **VDF-1** (NetworkPolicy allow-all bypass), minors **CODE-MIN-1/2/3**, **SEC-MIN-1**; see `audits/verified.md`, roadmap QA follow-ups |
| Remote CI at `0cc77c8` | PR #145 PR run 51351463387: `Rust compile and release build` + `Rust and PostgreSQL qualification` succeeded (trusted gate skipped on PR); Kubernetes Staging Manifest Validation run 51351463386 succeeded; Supabase RLS ACL/Tenant Hook qualification runs succeeded (workflows deleted in worktree); `rust-clippy`/`hadolint` template SARIF workflows `startup_failure` (not gates) |
| Local verification | **None run** (user said "never run local"); dirty tree unpushed, so prior remote CI does not qualify it |

## 2. Decisions

| ID | Decision |
|---|---|
| D-001 | Rust/Axum canonical; Python/FastAPI parity; PostgreSQL + Alembic single schema authority |
| D-002 | AGENTS owns repo facts; profile owns verified state/coordination; one owner per fact |
| D-003 | Evidence-bound verification: distinguish static inspection, remote CI and unrun checks; never claim unexecuted checks |
| D-004 | Session constraint: no local installs/tests/builds/Docker/Compose/qualification until user changes it |
| D-005 | Preserve dirty worktree; commits/pushes/merges/deploys require explicit approval; ask-gates apply |
| D-006 | Ponytail `lite`/`full` only, never `ultra`; never overrides AGENTS constraints/SQLx safety/dead-code tests |
| D-007 | Do not print or blindly edit `.devcontainer/.env`; fix via host setup script/user; values never enter this folder |

## 3. Progress log

- **2026-12-23:** Created and compressed `AGENTS PROFILE/` from static inspection of repo, docs, manifests, workflows and `.devcontainer/`. Recorded branch/PR/worktree, pipeline state, remote CI observations and local `.env` AI-credential gap. **No local checks; nothing committed/pushed.**
- **2026-12-23 (docs audit):** Static link/path/env inventory check across repo docs; fixed stale `docs/integration/AI-AGENT.md` links, `procurement.rs`/`fulfillment.rs` paths, missing AI-role env rows + `.env.example` names, stale pre-commit claim in `production-runbook.md`, and the roadmap's "no CI run at `0cc77c8`" note after confirming PR #145 checks. **No local checks; nothing committed/pushed.**
- **2026-12-23 (stale branch cleanup):** Static reference review after verifying no `arima` branch exists (default branch `main`; GitHub redirects `/branches/arima` → `/branches/main`). Removed `arima` from push/PR branch filters and `trusted-gate` dispatch condition in `arima-core-qualification.yml`, `dependency-security.yml`, `redis-qualification.yml`, and `security-scans.yml`; corrected `environment-variables.md` workflow wording and annotated the historical `finance-implementation-handoff.md` default-branch note. **No local checks; nothing committed/pushed.**
- **2026-12-23 (path filters):** Broadened `redis-qualification.yml` path filters to `.devcontainer/**` and added deployment runbooks (`pre-deployment-runbook.md`, `secure-deployment-onboarding.md`, `production-runbook.md`) to `kubernetes-staging-manifest-validation.yml`; updated `AGENTS.md` and `redis-best-practices.md` wording. **No local checks; nothing committed/pushed.**
- **2026-12-23 (smart triggers):** Audited workflow inputs and added path filters: dependency-security (`rust-toolchain.toml`, `install-rust-toolchain.sh`), security-scans (`rust-api/Cargo.toml`, `.github/trivy-exceptions.txt`), k8s staging validation (`install-trivy.sh`, `scan-container-images.sh`), php-integration (`api/openapi.yaml`), plus template hadolint (`Dockerfile`) and rust-clippy (`rust-api/**`, `rust-toolchain.toml`). Core qualification left unfiltered because it is the required gate; release/publisher are tag/workflow_call driven. **No local checks; nothing committed/pushed.**
- **2026-12-23 (prior repo state, not re-executed):** QA re-run 82/100 PASS at `0cc77c8`; devops remediation commits `6eea775..0cc77c8`; dirty tree also has Redis qualification additions and identity-provider/Supabase changes. Earlier history: `progress.md`, `.ship/gates/4_qa.md`, `RELEASE-EVIDENCE-v0.1.0.md`.

## 4. Open threads

| ID | Thread | Next action |
|---|---|---|
| T-001 | Dirty branch/worktree + PR #145; includes devcontainer, CI/docs/Rust, Supabase removal, Redis qualification, ship artifacts | Review/scope with user; preserve changes; commit/push/merge only on approval |
| T-002 | Ignored `.devcontainer/.env` lacks AI-role names; current `postCreate` (`--in-container`) fails closed | On host backfill via `scripts/dev-env-setup.sh --generate-env-only` (adds AI user/password, not `.env` URL) or user updates ignored env, then reopen container; never print values |
| T-003 | Open QA findings CODE-MAJ-1, VDF-1 + minors CODE-MIN-1/2/3, SEC-MIN-1; verification gaps | Fix with tests in phase-5 scope; qualify exact pushed head remotely |
| T-004 | Staging prerequisites P6-1..P6-8 (owner inputs: kubeconfig, OIDC, webhook, secret delivery, approved NetworkPolicy, alerting, backups) | Track roadmap/`progress.md`; deploy only via approved gated dispatch (`confirm=arima-staging`) |
| T-005 | Profile untracked; no local checks; no CI on this state | Commit only with approval; optionally add MEMORY to `opencode.json` instructions with approval |
| T-006 | Open Dependabot/CI PRs (#122, #133–#137); template SARIF workflows fail at startup and are not gates | Triage separately; verify exact-head CI after approval |

## 5. Verification ledger

| Check | Result |
|---|---|
| `git status --short --branch`, `git rev-parse`, `git rev-list --count` | ✅ Branch/head `0cc77c8`, 6 ahead/0 behind `origin/main`, 58 tracked M/D + 8 untracked status entries (`AGENTS PROFILE/` + 7 files) |
| `git ls-files \| wc -l`; `git rev-list --count HEAD` | ✅ 263 files; 1188 commits |
| Static reads: AGENTS/opencode/progress/manifests/pre-commit/docs/workflows/scripts | ✅ Inspected and recorded |
| Static reads: `.devcontainer/*`; `.env` key names/mode/ignore only | ✅ Topology/digests/bootstrap verified; mode 600 ignored; 23 keys, AI keys absent; no values printed |
| Static docs audit: markdown links, backticked paths, env names vs source/scripts | ✅ Broken AI-AGENT link removed; stale fulfillment/procurement paths and env inventory fixed; 0 remaining broken markdown links (excluding intentional historical/proposed refs) |
| Static stale-branch audit: workflow triggers/gates/docs for `arima` refs | ✅ No on-disk stale `arima` branch refs remain; `arima` removed from 4 workflow branch filters + trusted-gate condition; docs corrected; historical handoff annotated |
| `gh pr list --state open`, `gh run list --branch fix/devops-audit-remediation`, `gh run view`, `gh pr view 145` | ✅ 7 open PRs, #145 open @ `0cc77c8`; core + staging qualification succeeded (trusted gate skipped on PR); template SARIF startup failures |
| `cargo` fmt/clippy/test/build; pytest/ruff/alembic/qualification | ⬜ **Not run** — user instruction "never run local" |
| Docker/Compose/Dev Container startup or `postCreate` | ⬜ **Not run** |
| Exact-head CI for current worktree | ⬜ Not available (uncommitted/unpushed) |

## 6. Environment & config pointers

- Full env contract: `docs/operations/environment-variables.md`, `docs/operations/outbox-worker.md`; source reads beat stale docs.
- Local env: `.devcontainer/.env` (ignored, 600) — DB/admin/runtime/migrator/outbox credentials and URLs, OIDC/LLM vars, `PORT`, `RUST_LOG`; AI names missing (T-002). Full key list in [TOOLS.md](TOOLS.md) §3.
- Project `../opencode.json`: loads only `CODING-STANDARDS.md`; permissions; `arima-reviewer` read-only subagent; `/arima-check`, `/arima-qualify`, `/arima-review`.
- Global OpenCode: default agent `dev-coder`; MCP `context7` only. No repo MCP servers.

## 7. Amnesia rules

1. Read `AGENTS.md` → `MEMORY.md` §1/§4/§5 → `git status --short --branch` + `git log --oneline -6`.
2. Re-run source commands before trusting any snapshot claim; branch/worktree/CI drift quickly.
3. Check §2 before re-deciding; log new drift in §4 and append §3/§5 with actual evidence only.

# IMPROVEMENTS — Prioritized Backlog

Referenced from [MEMORY.md](MEMORY.md) (`T-00x` ↔ `IMP-Px-x`) and routed via [SKILLS.md](SKILLS.md). Status: ⬜ not started · 🟡 in progress · ✅ done with evidence. Product status stays in `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md`.

## P0 — Correctness gates

| ID | Item | Verify |
|---|---|---|
| ⬜ **IMP-P0-1** | Close **CODE-MAJ-1**: wire/derive `ARIMA_DB_AI_URL` on every deployment surface (Compose app-1/app-2, CI API step, staging manifests) with fail/log if absent | Static proof all surfaces set/derive it + exact-head remote qualification/tests |
| ⬜ **IMP-P0-2** | Close **VDF-1**: reject allow-all NetworkPolicy exception rules in `staging-deploy-preflight.py` (`validate_network_policies`) and extend `tests/test_staging_deploy_preflight.py` | Remote staging validation at exact head |
| ⬜ **IMP-P0-3** | Fix stale ignored `.devcontainer/.env` missing AI-role names (T-002) via host backfill/reopen container | Static key-name check; container `postCreate` when runtime allowed |
| ⬜ **IMP-P0-4** | Review/preserve/land current dirty worktree + PR #145 scope (devcontainer, identity/Supabase removal, Redis qualification, docs/CI) | `git diff` review + exact-head CI after approved push |

## P1 — QA follow-ups & verification

| ID | Item | Verify |
|---|---|---|
| ⬜ **IMP-P1-1** | Close minors: **CODE-MIN-1** AI audit transaction, **CODE-MIN-2** migration `0036` downgrade/runbook, **SEC-MIN-1** role-name validation, **CODE-MIN-3** wrapper cleanup | Targeted tests + remote qualification + review closure |
| ⬜ **IMP-P1-2** | Close verification gaps: add posted-invoice immutability canary to qualification `--require` list; runtime-role tests for `ai_agent_runs`/`journal_lines` | Exact-head qualification shows required tests ran, not skipped |
| ⬜ **IMP-P1-3** | Resolve staging prerequisites **P6-1..P6-8** (kubeconfig, OIDC, webhook, secret delivery, approved NetworkPolicy, alerting, backups) | Gated staging workflow + preflight/pre-deploy checks; owner inputs |
| ⬜ **IMP-P1-4** | Review/land untracked Redis qualification (workflow/scripts/docs) keeping Redis optional/non-authoritative | `redis-qualification.yml` at exact head + docs/AGENTS consistency |
| ⬜ **IMP-P1-5** | Decide profile auto-load/cross-link: optionally add MEMORY to `opencode.json` instructions + AGENTS key references (approval required) | Valid JSON; no duplicate facts; links resolve |
| ⬜ **IMP-P1-6** | Triage open PRs #122, #133–#137 with existing pin/CI discipline; never treat template SARIF startup failures as gates | Per-PR review + CI; merge only with approval |

## P2 — Longer-term

| ID | Item | Reference |
|---|---|---|
| ⬜ **IMP-P2-1** | Track v0.1.0 roadmap phases 0–6 in dependency order; status only in roadmap | `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` |
| ⬜ **IMP-P2-2** | Expand exact-head staging/release evidence: images, container smoke, backup/restore, rollback rehearsal | `RELEASE-EVIDENCE-v0.1.0.md`, pre-deployment runbook, staging workflow |
| ⬜ **IMP-P2-3** | Periodic static audit of profile/devcontainer/OpenCode config drift | `AGENTS PROFILE/`, `.devcontainer/` |
| ⬜ **IMP-P2-4** | Revisit deferred capabilities only via scoped requirement/ADR | Roadmap deferred section; ADRs |

## Rules

Pull highest-priority item touching open files; no P2 while P0 open without user direction. Status changes need evidence and MEMORY append. New items get IDs and MEMORY links. Commit/push/merge only with approval; honor ask-gates and all AGENTS non-negotiables.

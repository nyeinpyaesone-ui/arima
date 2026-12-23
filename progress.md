# Progress

> Dated changelog — newest entries on top. When it disagrees with the code, trust the code and
> update this file. Add a `## YYYY-MM-DD` section per meaningful change (what changed, why, result,
> pipeline phase).

## 2026-12-23 — QA re-run (phase 4) + devops fixes (phase 5, partial)

- **QA re-run (phase 4):** panel + verifier + judge re-run at HEAD `0cc77c8`; score **82/100 PASS**
  (threshold 70), gate recorded in `.ship/gates/4_qa.md`. Verified: 0 critical · 2 major · 4 minor
  (`audits/verified.md`).
- **Devops re-audit remediation (phase 5):** all 5 devops findings fixed — MAJOR 1 AI-role
  credentials wired/fail-closed (`6eea775`), MAJOR 2 live default-deny NetworkPolicy validation on
  the deploy path (`9fe4093`), MINOR 1 `ARIMA_BUILD_REVISION` injected from image digest
  (`0cc77c8`), MINOR 2 AGENTS.md `workflow_call` claim removed (`0cbbbbb`), MINOR 3 pre-deployment
  runbook synced to `0036` (`cd05c06`). Verified FIXED in `audits/verified.md`.
- **Open (routed to phase 5 Fix):** CODE-MAJ-1 — `ARIMA_DB_AI_URL` set by no deployment (least
  privilege AI role inert at runtime); VDF-1 — live NetworkPolicy content check misses allow-all
  rules without an explicit broad CIDR (empty rule / empty podSelector). Minors + verification
  gaps queued in `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md`.
- **Verification executed locally:** `pytest tests/test_staging_deploy_preflight.py` (13 passed),
  `ruff check app migrations tests` (clean), `bash -n scripts/dev-env-setup.sh`, workflow YAML parse
  and embedded heredoc checks; `cargo check`/`fmt --check` also pass on the current worktree
  (including the in-progress identity-provider refactor). Full DB/cluster/CI qualification still
  pending on a CI run at HEAD.
- **Audit follow-ups (2026-12-23):** corrected the `0036` reversibility wording in the runbook to
  match actual downgrade behavior (tracked with CODE-MIN-2), added trailing newline to
  `staging-deploy-preflight.py`; audit found no new functional defect in the devops fixes.
- **Note:** commits `0cbbbbb`–`0cc77c8` are on local branch `fix/devops-audit-remediation`
  (unpushed); working tree also carries unrelated in-progress identity-provider edits.

## Pending
### Urgent
- Close verified MAJORs CODE-MAJ-1 and VDF-1 in phase 5, then re-run QA (4→5→4 loop).

### Backlog
- Open minors CODE-MIN-1/2/3 and SEC-MIN-1 (see roadmap QA follow-ups).
- P6-1..P6-8 staging prerequisites (owner inputs: kubeconfig, OIDC, webhook, secret delivery,
  approved NetworkPolicy, alert channel, backups).

## Deploy log
| Date | What shipped | Result | Rollback point |
|---|---|---|---|

# SUB-AGENTS — Roster, Routing & Handoff

Scope: **who does the work**. Tools in [TOOLS.md](TOOLS.md); routing in [SKILLS.md](SKILLS.md).

## Roster

| Agent | Use for | Limits |
|---|---|---|
| `explore` | Read-only searches, file/doc digests, "where/what" questions | No writes |
| `dev-planner` | Read-only implementation/architecture planning | No edits |
| `dev-reviewer` | Independent correctness/security/regression review | Read-only |
| `general` | Self-contained multi-step work not requiring profile writes | Higher context cost; specify scope/verification |
| `arima-reviewer` (repo config) | ARIMA-specific read-only review; powers `/arima-review` | Edit/shell/subagent all denied |
| `ship-*` | Ship pipeline tasks when `.ship/` context applies | Context-specific; don't invoke blindly |

## Routing

1. Read-heavy/open-ended/≥3 files/large output → `explore`.
2. Clear self-contained deliverable → `general`, with explicit read/write mode and constraints.
3. Review → `dev-reviewer` or `arima-reviewer`; reviewers never edit.
4. **Never delegate:** `opencode.json`/skill/profile/config edits, commits/pushes, ask-gated ops, secrets, or writing `AGENTS PROFILE/*`.
5. Tell every child: **no local installs/tests/builds/Docker/Compose/qualification** under current instruction; static/read-only git+gh only; never expose `.devcontainer/.env` values.
6. One owner per file; check dirty tree before concurrent edits; sequence inspect → edit → verify.

## Handoff template

```
Task: <3-5 words>
Working dir: /home/devuser/workspace/arima
Mode: research only | write code
Target: <paths/keywords>; ignore .git, target, .venv, node_modules, .devcontainer/.env values
Constraints: No local installs/tests/builds/Docker/Compose/qualification. No secrets. Preserve dirty worktree.
Do: <steps>
Verify: <read-only evidence or remote CI; list unrun checks>
Return: compact digest, <max words, path:line citations>
```

## Escalation

Child stops and returns evidence on write conflict, unexpected dirty diff, unresolved failure, secret/prod/`opencode.json` request, or contradiction with `MEMORY.md` §1. Main agent logs drift in MEMORY §4.

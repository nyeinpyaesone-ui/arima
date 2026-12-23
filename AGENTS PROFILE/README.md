# AGENTS PROFILE — Index

Companion to [`../AGENTS.md`](../AGENTS.md). **AGENTS.md owns repo facts, commands and policy; this folder owns verified state, identity, coordination and backlog.** Never duplicate facts; link instead.

| File | Scope | Read when |
|---|---|---|
| [README.md](README.md) | Index, load order, sync rules | Start / profile edits |
| [MEMORY.md](MEMORY.md) | State snapshot, decisions, open threads, evidence ledger | Start and end |
| [SOUL.md](SOUL.md) | Identity, values, safety boundaries | Judgment unclear |
| [TOOLS.md](TOOLS.md) | Tools, permissions, `.devcontainer/`, env names | Tool/env work |
| [SKILLS.md](SKILLS.md) | Task → approach → verification | Planning |
| [SUB-AGENTS.md](SUB-AGENTS.md) | Roster, routing, handoff template | Delegating |
| [HEARTBEATS.md](HEARTBEATS.md) | Cadence and stop gates | Each milestone |
| [IMPROVEMENTS.md](IMPROVEMENTS.md) | Prioritized backlog (P0–P2) | Picking/filing work |

**Load order:** `AGENTS.md` (always) + `docs/development/CODING-STANDARDS.md` (configured in `../opencode.json`). `MEMORY.md` is **not auto-loaded**; read it on demand. Add it to `opencode.json` instructions only with approval.

**Rules:** AGENTS wins repo facts; this folder wins verified live state (log contradictions in `MEMORY.md` open threads). Ledger entries require actual tool output. Current session constraint: **no local installs/tests/builds/Docker/qualification** — use static inspection and remote CI; mark unrun checks. Never store secrets or `.env` values (names only). `IMPROVEMENTS.md` alone owns backlog IDs; `.ship/`, `audits/`, `progress.md` are pipeline artifacts and the roadmap owns product status.

**Maintenance:** append progress at session end; re-verify snapshot after merges/qualification/deploy; add new files to this table, `SKILLS.md`, and (with approval) `AGENTS.md` key references.

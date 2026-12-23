# HEARTBEATS — Cadence & Gates

Facts/commands: [`AGENTS.md`](../AGENTS.md) · state: [MEMORY.md](MEMORY.md) · routing: [SKILLS.md](SKILLS.md). **Current constraint: no local installs/tests/builds/Docker/Compose/qualification** — static inspection and remote CI only.

## Beat A — Session start

- [ ] Read `AGENTS.md`; read `MEMORY.md` §1/§4/§5 on demand (not auto-loaded).
- [ ] Read-only check: `git status --short --branch`, `git log --oneline -6`, drift count vs `origin/main`; PR/CI only if relevant.
- [ ] Protect dirty worktree (T-001); inspect `.devcontainer` only if task requires; `.env` key names/mode only.
- [ ] Pick work from MEMORY §4 / [IMPROVEMENTS.md](IMPROVEMENTS.md); plan non-trivial tasks.

## Beat B — After edits

- [ ] Re-read diff: no secrets/env values/ignored files; preserve user changes.
- [ ] Rust: module boundaries, tenant/permission/idempotency/audit, safe SQLx, exact money, no prod unwrap.
- [ ] Python: parity/contract and same domain constraints.
- [ ] Migration/grants: new revision only, `ARIMA_DB_RUNTIME_USER`, grant/verify SQL aligned.
- [ ] Route/OpenAPI: nesting rules, `api/openapi.yaml`, contract tests.
- [ ] Staging/outbox: path-filter workflow/tests/docs + metrics grant list updated.
- [ ] Devcontainer/scripts: fail-closed AI password, secret hygiene, topology/env updated consistently.
- [ ] Run only permitted checks; mark runtime/test gates **not run** under current constraint.

## Beat C — Before reporting done

- [ ] Claims backed by actual output; separate static inspection, remote CI and unrun checks.
- [ ] Update MEMORY §5 honestly (✅ observed / ⬜ not run); never promote unrun to ✅.
- [ ] Update MEMORY §1/§2/§4 for changed state/decisions/threads.
- [ ] Confirm deliverable path/scope; concise report of changed files + verification limits.

## Beat D — Session end

- [ ] Append MEMORY §3 (actual work only); refresh §1; move/close §4 threads.
- [ ] No commit/push unless asked; if approved: explicit paths, inspect cached diff, ask-gates; never stage `.devcontainer/.env`.

## Red flags → stop

| Signal | Action |
|---|---|
| Unexpected result/contradiction | Log drift in MEMORY §4 before "done" |
| Dirty files not yours | Map origin first; never clobber |
| `.devcontainer/.env` missing AI keys | Record T-002; never print values |
| `ARIMA_DB_AI_URL` unwired | Open CODE-MAJ-1; role not active |
| `gh` TLS/timeout/unknown JSON field | Treat as unverified, not repo truth |
| About to push/workflow-run/merge/deploy/`rm -rf` | Ask-gate; wait for user |
| Tempted to run local tests/builds | Stop; stay static/remote |

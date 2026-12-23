# SKILLS — Task → Approach → Verification

Owners: facts/policy → [`AGENTS.md`](../AGENTS.md); state → [MEMORY.md](MEMORY.md); tools → [TOOLS.md](TOOLS.md); delegation → [SUB-AGENTS.md](SUB-AGENTS.md); gates → [HEARTBEATS.md](HEARTBEATS.md); backlog → [IMPROVEMENTS.md](IMPROVEMENTS.md).

No repo-local skills exist; relevant global skills (when exposed) include `dev-rust`, `dev-python`, `dev-web`, `dev-postgres`, `dev-git`, `dev-review`, `deep-research`, `ponytail` (`lite`/`full` only), `ship*`, OpenCode/Context7 guidance. **Current constraint: no local installs/tests/builds/Docker/qualification** — use static inspection and exact-head remote CI; mark unrun checks.

| Task | Approach | Verification gate |
|---|---|---|
| OpenCode config/skills/agents | Consult OpenCode guidance; preserve gates; JSON valid | Static diff/JSON review; no weakened permissions/secrets |
| Understand/find code | Read AGENTS; locate definition/consumers; cite `path:line` | Static source evidence; label inference |
| Rust API feature/bug | Follow module/service/repo patterns; bin-only dead-code rule; safe SQLx; no unwrap on prod paths | Remote `arima-core-qualification.yml` at exact head (local cargo only if later permitted) |
| Python parity feature/bug | Match Rust/API contract; exact money; tenant context transaction-local | Remote Python steps in core qualification; local ruff/pytest only if permitted |
| DB migration | New single-parent Alembic revision; never edit applied; export `ARIMA_DB_RUNTIME_USER`; safe downgrade SQL | Exact-head DB qualification + runtime-security SQL |
| Grants/roles/SECURITY DEFINER | Update `grant-runtime-privileges.sql`; keep `verify-runtime-security.sql` green | `tests/test_tenant_rls.py` / qualification via CI |
| Business route/OpenAPI | Business routes omit `/api/v1` in `.route(...)`; service routes top-level; update `api/openapi.yaml` + contract tests | `check-openapi-coverage.sh` (textual method+path only) via CI |
| Financial/inventory writes | Tenant-scoped, permission-checked, idempotent, audited, transactional; exact `NUMERIC`; outbox for external delivery | Remote qualification + security/review of diff |
| Outbox worker | Update `docs/operations/outbox-worker.md` + metrics grant list; at-least-once; bounded lease/retry; no DB tx over network | `test-outbox-worker.sh` via remote qualification; track skips |
| Web assets | Vanilla HTML/CSS/JS embedded via `include_str!`; rebuild Rust linkage | Remote Rust build/tests |
| K8s staging/preflight | Path-filtered workflow; update `tests/test_staging_deploy_preflight.py`; digest-pinned; never manual `kubectl apply` | Remote staging validation at exact head; gated dispatch only |
| Devcontainer/Compose | Inspect `.devcontainer/` + setup/runner scripts; preserve secret hygiene and fail-closed bootstrap | Static review; runtime only when permitted (not covered by remote CI) |
| Docs/profile | Match existing tables/voice; one owner per fact; update links; append MEMORY | Link/path check; no secrets/stale claims |
| Git commit/PR | Stage explicit paths; inspect cached diff; ask-gates | `git status`, `git diff --cached --stat`; no secret/ignored env |
| CI/workflow change | Follow existing runner/digest/path-filter conventions; distinguish template SARIF traps | Trigger/filter review + pushed exact-head run |
| Review/audit | Use `/arima-review` or `dev-reviewer`; only introduced lines; realistic failure paths | Evidence with `path:line`; state checks run/skipped |
| Security-sensitive work | Names only for secrets; ask before secret/deploy changes; verify authz/RLS/outbox boundaries | No secret exposure; review checklist; ask-gates |
| Large/ambiguous research | Read-only `explore`/`deep-research`; compact digest with sources | Citations; bounded output |
| User decision needed | `question` with concrete options (recommend first) | Record durable choice in MEMORY |
| Profile maintenance | Main agent only; no delegation; cross-links and IDs intact | Index matches files; IDs resolve |

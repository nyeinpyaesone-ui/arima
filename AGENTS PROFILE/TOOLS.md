# TOOLS — Tools, Permissions, Devcontainer & Environment

Repo commands and policy belong in [`../AGENTS.md`](../AGENTS.md); task routing in [SKILLS.md](SKILLS.md).

## 1. Session tools

- **Read/Search:** `read`, `glob`, `grep` — read before editing; scope paths to avoid `.git`, `target`, `.venv`, `node_modules`.
- **Edit/Write:** `edit`, `write` — preserve existing changes, no secrets.
- **Shell:** `shell` — read-only git/gh/static inspection preferred under current no-local-workload constraint; quote `AGENTS PROFILE/` paths.
- **Web/MCP:** `webfetch`, `websearch` (may fail HTTP 402 here; prefer `webfetch`/Context7); `context7` MCP accessed via `execute` after `search`; consult docs before asserting library APIs/behavior.
- **Coordination:** `question`, `subagent`, `skill`. No Playwright/Postgres/other MCP servers configured.

## 2. Repo config & permission gates (`../opencode.json`)

- `instructions`: `docs/development/CODING-STANDARDS.md`; watcher ignores `target/**`, `.venv/**`, `node_modules/**`, `.devcontainer/.env`, `**.log`.
- `arima-reviewer`: read-only subagent (edit/shell/subagent denied); reports severity/Scenario/Impact/Evidence/Fix and checks run/skipped.
- Commands: `/arima-check`, `/arima-qualify`, `/arima-review`.
- Gates: `git push *`, `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` → **ask**; `cargo publish *` → **deny**. Also ask before commits/force pushes/merges/deployments. Stage explicit paths only.

## 3. `.devcontainer/` snapshot (verified static 2026-12-23)

- **Services:** `app-1` + `app-2` (local image from `.devcontainer/Dockerfile`, repo mount `/workspaces/arima`, `working_dir: /workspaces/arima`, `command: sleep infinity`, user `vscode`, DB/OIDC/LLM env), `nginx` (digest-pinned 1.30.8-alpine, mounts `../nginx/default.conf:ro`, `nginx -t` healthcheck), `db` (digest-pinned Postgres 17-alpine, volume `arima-postgres-data`, `pg_isready` healthcheck). Profiles: `outbox` (root `Dockerfile.outbox-worker`, 45s stop grace) and `redis` (digest-pinned 7.4-alpine, read-only/non-root `999:999`, cap drop ALL, no-new-privileges, tmpfs `/data`, no volume/persistence, memory/pids limits).
- **Ports:** `app-1` `127.0.0.1:8000`; `app-2` internal only; nginx `127.0.0.1:8080`; db `127.0.0.1:${ARIMA_DB_HOST_PORT:-5432}`; redis loopback `${ARIMA_REDIS_HOST_PORT:-6379}`.
- **Dockerfile:** pinned `rust:1.100.1-bookworm` + Python 3.12 Bookworm bases; copies Rust toolchain; adds `postgresql-client`, `rustfmt`, `clippy`; user `vscode`.
- **devcontainer.json:** service `app-1`; workspace `/workspaces/arima`; `initializeCommand` runs host `scripts/dev-env-setup.sh --generate-env-only`; `postCreateCommand` runs `scripts/dev-env-setup.sh --in-container`; forward 8000, `nginx:8080`, 5432; Python/Pylance/Ruff/rust-analyzer/YAML extensions; pytest enabled on `tests`.
- **Ignored `.devcontainer/.env`:** mode 600, gitignored. 23 key names present: `ARIMA_DB_NAME`, `ARIMA_DB_HOST_PORT`, `ARIMA_DB_ADMIN_USER/PASSWORD/URL`, `ARIMA_DB_RUNTIME_USER/PASSWORD`, `DATABASE_URL`, `RUST_DATABASE_URL`, `ARIMA_DB_MIGRATOR_USER/PASSWORD`, `MIGRATION_DATABASE_URL`, `ARIMA_DB_OUTBOX_PASSWORD`, `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OIDC_ISSUER/AUDIENCE/TENANT_CLAIM`, `ARIMA_LLM_PROVIDER/BASE_URL/MODEL/TIMEOUT_SECS`, `PORT`, `RUST_LOG`. **Missing `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD`/`ARIMA_DB_AI_URL`** (and OIDC JWKS/client, LLM API key); host backfill adds AI user/password only, not `.env` URL, and in-container bootstrap fails closed on empty AI password. Compose maps no `ARIMA_DB_AI_URL` (CODE-MAJ-1). Never print values.

## 4. Commands & scripts

Canonical commands: `AGENTS.md → Commands`. Local stack wrapper: `bash scripts/arima-rust.sh up|down|setup|build|check|run|start|logs|redis-up|redis-check|redis-down`; `down` preserves Postgres volume. Do not run under current constraint.

Scripts: `dev-env-setup.sh`, `arima-rust.sh`; `ci/` (toolchain/trivy/scan/release helpers, `resolve-alembic-head.py`); `db/` (`bootstrap-roles.sql`, `grant-runtime-privileges.sql`, `verify-runtime-security.sql`); `operations/` (`requeue-outbox-dead-letter.sh`, `staging-deploy-preflight.py`); `qualification/` (OpenAPI coverage/validation, Rust/outbox/nginx/recovery/RLS/webhook tests, Redis scripts currently untracked).

## 5. Environment names (never values)

Contract: `docs/operations/environment-variables.md`, `docs/operations/outbox-worker.md`; source reads authoritative.

- DB/URLs: `ARIMA_DB_NAME`, `ARIMA_DB_HOST_PORT`, `ARIMA_DB_ADMIN_USER/PASSWORD/URL`, `ARIMA_DB_RUNTIME_USER/PASSWORD`, `DATABASE_URL`, `RUST_DATABASE_URL`, `ARIMA_DB_MIGRATOR_USER/PASSWORD`, `MIGRATION_DATABASE_URL`, `ARIMA_DB_OUTBOX_PASSWORD`, `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_DB_AI_USER/PASSWORD/URL`.
- OIDC: `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, `ARIMA_OIDC_JWKS_URL`, `ARIMA_OIDC_CLIENT_ID`, `ARIMA_OIDC_TENANT_CLAIM`.
- LLM: `ARIMA_LLM_PROVIDER`, `ARIMA_LLM_BASE_URL`, `ARIMA_LLM_MODEL`, `ARIMA_LLM_API_KEY`, `ARIMA_LLM_TIMEOUT_SECS`.
- Runtime/worker: `PORT`, `RUST_LOG`, `ARIMA_OUTBOX_*` (see outbox doc). `.env*` files are read-only; `.devcontainer/.env` ignored.

## 6. Key docs

- Entry/rules/standards: `README.md`, `AGENTS.md`, `docs/development/{CODING-STANDARDS,DEVELOPER-GUIDE,ENGINEERING-PLAYBOOK,local-runtime}.md`.
- Architecture/ADRs: `docs/architecture/` (ADRs 008–015, target architecture, RLS/audit, transaction boundaries, repository structure).
- Operations/integration: `docs/operations/` (roadmap, K8s staging plan, env, outbox, runbooks, Redis, CI/runners); `docs/integration/API-CONTRACT.md`, webhook contract, requirement registers.
- Code truth: `rust-api/src/main.rs`, `api/openapi.yaml`, `migrations/versions/`, `scripts/db/`, `.github/workflows/`.

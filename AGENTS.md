# AGENTS.md

Compact repo guidance. Detailed rules live in `README*`, `docs/` (lifecycle/review procedure: `docs/development/ENGINEERING-PLAYBOOK.md`), and the global workspace standards (`~/.config/opencode/AGENTS.md`).

## Architecture

- Rust (Axum/Tokio/SQLx, crate/package `arima-api` in `rust-api/`, edition 2024) is the canonical backend; the toolchain is pinned by `rust-toolchain.toml` (channel 1.100.1, rustfmt + clippy).
- One module per domain under `rust-api/src/`; `main.rs` is the composition root. The outbox worker binary is `rust-api/src/bin/outbox-worker.rs`.
- `web/` is embedded into the API binary via `include_str!` in `main.rs` and served at `/app/`; after editing preview HTML/CSS/JS, rebuild or rerun Rust (a Rust test asserts the asset linkage), otherwise the change is invisible.
- `app/` (Python/FastAPI) is the compatibility and behavioral-parity reference until cutover gates pass (reviewed Rust image, verified `/health/ready`, independent Rust/PostgreSQL/security review, staging, backup/restore, explicit approval). The root `Dockerfile` stays on Python during parity work and production runs it via Railway (`ARIMA Ops / production`; former Render service decommissioned 2026-12-12) — trust the root Dockerfile over deploy-host prose.
- Modular monolith only: no services, broker, K8s, or frontend tree without an accepted ADR; keep domain/application rules, HTTP transport, persistence, and external adapters separated; ADRs are append-only in spirit (supersede by a new ADR). ADR-009/010 are Accepted for v0.1.0; ADR-011 (Kubernetes staging, accepted) covers staging only — `k8s/staging/` manifests use inert zero-digest placeholders and are not deployable as-is.
- PostgreSQL is authoritative. `migrations/` (Alembic) is the single schema lineage (head `0026_supplier_advances_force_rls`); never rename, reorder, or edit applied revisions and do not add parallel SQLx migrations. `supabase/migrations/` is a separate Supabase CLI lineage for auth/RLS SQL — do not confuse the two, and do not reapply hosted migrations already recorded in the hosted ledger (e.g. `20261210045833_...`).
- `api/openapi.yaml` is the OpenAPI contract. Every registered `.route(...)` needs a matching method + path + operation, and `scripts/qualification/check-openapi-coverage.sh` (requires `python3`) also fails when `operationId:` count is below the registered route count. The gate does not prove schema/runtime parity.
- API parity contract for Python-vs-Rust behavior: `docs/integration/API-CONTRACT.md`.
- New behavior goes into the owning module and shared domain primitives; do not register duplicate routes or copy domain logic into another module.
- SQLx 0.9: `sqlx::query` requires `SqlSafeStr` — dynamic SQL is only allowed via audited `sqlx::AssertSqlSafe(...)` with identifiers selected by code branches and all values bound as parameters. The crate is postgres-only (`default-features=false`; no `query!` macros in this codebase).
- jsonwebtoken 12: exactly one crypto backend feature must be enabled (`rust_crypto` here — neither/both panics at first encode/decode); `from_secret`/key constructors return `Result` — propagate, don't unwrap on production paths.

## Commands

Dependency-sensitive steps use `--locked`; clippy denies warnings. Run from the repo root.

Rust:

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo test --manifest-path rust-api/Cargo.toml --locked contract::tests::pagination_accepts_bounded_request  # single test = substring filter
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
cargo metadata --manifest-path rust-api/Cargo.toml --locked --no-deps --format-version 1
```

Focused qualification and schema:

```bash
bash scripts/qualification/check-openapi-coverage.sh          # needs python3
bash scripts/qualification/run-rust-qualification.sh          # needs RUST_DATABASE_URL, psql, pg_isready; asserts runtime role is non-superuser/NOBYPASSRLS
bash scripts/qualification/test-outbox-worker.sh              # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head
```

## Local stack

- Requires Docker Engine and Compose v2 on the Docker host; bootstrap creates `.devcontainer/.env`.
- host bootstrap: `bash scripts/dev-env-setup.sh --generate-env-only`
- inside the Dev Container (`postCreateCommand`): `bash scripts/dev-env-setup.sh --in-container` (CI adds `--skip-rust-checks`)
- `bash scripts/arima-rust.sh <command>`; commands: setup, build, check, run, start, up, logs, down. `check` runs fmt, clippy, and DB-backed tests.
- Do not delete `.devcontainer/.env` while retaining the PostgreSQL volume; setup fails closed.
- Local topology: two Rust API instances behind Nginx (least-connections, passive failover, bounded retry); API direct at `127.0.0.1:8000`, Nginx at `127.0.0.1:8080`; both instances share the PostgreSQL database (no per-process state); do not remove the `arima-postgres-data` volume to reset. A direct `cargo run` binds `PORT` (default 10000), so the preview is `localhost:10000/app/` direct vs `localhost:8080/app/` through Compose/Nginx.
- The outbox worker is opt-in via the `outbox` Compose profile and is not started by the default workspace; it requires `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS except loopback, no embedded credentials/query/fragment) and `ARIMA_OUTBOX_WEBHOOK_SECRET` (>= 32 characters).

## Python parity

- Use the `.venv` created by bootstrap and run from the repo root; pyproject sets ruff line-length 100, target py312, pytest `testpaths = ["tests"]`, `pythonpath = ["."]`, addopts `-q`.
- DB-backed tests skip unless `DATABASE_URL` or `RUST_DATABASE_URL` is set; tenant/RLS tests provision and verify a non-owner, `NOBYPASSRLS` runtime role.
- `.venv/bin/ruff check app migrations tests`
- `.venv/bin/pytest`

## Route mounting

- Version REST resources under `/api/v1`. Business routes are declared without the `/api/v1` prefix in `.route(...)` across `rust-api/src/*.rs`, but `main.rs` nests all business routers under `/api/v1` (`Router::nest("/api/v1", ...)`). Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) are top-level; the preview route is registered as `/app/` while the spec path is `/app` (no trailing slash).
- `api/openapi.yaml` documents business paths with the `/api/v1` prefix; the coverage script accepts either the unprefixed or the `/api/v1`-prefixed candidate for business routes.

## Environment

- DB connections: `RUST_DATABASE_URL` (or legacy `DATABASE_URL`) for the Rust API; `MIGRATION_DATABASE_URL` for Alembic; `ARIMA_OUTBOX_DATABASE_URL` for the outbox worker. The Rust API requires one of the first two and reads `PORT` for the bind (default 10000).
- OIDC: issuer from `SUPABASE_URL` or `ARIMA_OIDC_ISSUER`; audience `authenticated` (or `ARIMA_OIDC_AUDIENCE`); tenant claim `tenant_id` (or `ARIMA_OIDC_TENANT_CLAIM`). The API can start without OIDC, but protected requests fail closed.
- The Supabase tenant-claim hook (disabled locally) requires a trusted admin provisioning service to write `public.arima_tenant_memberships` and set `auth.users.raw_app_meta_data.active_tenant_id`; memberships are keyed by `(auth_user_id, tenant_id)` and only `status = 'active'` may be selected; never use `user_metadata`; missing, malformed, suspended, revoked, or unknown membership fails token issuance closed. The hook emits only the `tenant_id` claim (as a UUID); permissions are resolved from the API's own database after issuer, subject and tenant verification.
- OpenCode MCP (repo-local `opencode.json`): declares only the `github` server — remote `https://api.githubcopilot.com/mcp/`, `oauth: false`, header auth `Bearer {env:GITHUB_TOKEN}`, toolsets `default,actions,dependabot,code_security,security_advisories,notifications`. The token must exist in the OpenCode **service** environment (`opencode service set env GITHUB_TOKEN …` + restart); exporting it in a shell that launched the client does nothing for the already-running service. The user-global config mirrors this `github` server exactly — change auth/toolsets in both places together (a higher-precedence project config replaces the whole same-named server object).
- Additional integrated MCP servers are user-global (not committed): `supabase` (remote, read-only), `vercel` (remote, OAuth), `railway` (remote, OAuth), and `git` (local `mcp-server-git` confined with `--repository` to the target checkout). Verify with `opencode mcp list`; when a server needs auth, sign in via `/mcps` — do not commit machine-specific command paths, project URLs with credentials, or OAuth tokens (credentials live outside project config). No project plugins are declared in repo `opencode.json`; repo-local skills under `.agents/skills/` (`supabase`, `supabase-postgres-best-practices`) are installed per machine with the skills CLI, excluded via `.git/info/exclude`, and refreshed with `npx skills update -p -y` — do not commit them.

## Testing

- Rust tests need a reachable PostgreSQL: DB-backed unit tests use `ARIMA_DB_ADMIN_URL`; the readiness test and other handler tests use `RUST_DATABASE_URL`; the outbox integration test uses `ARIMA_DB_ADMIN_URL` and `ARIMA_OUTBOX_DATABASE_URL`; `GET /health/ready` requires a successful `SELECT 1`, `GET /health/live` does not. Without those env vars the Rust DB-backed tests **panic** (`NotPresent`) rather than skip — that is an environment failure, not a code failure.
- A passing Rust health/auth slice test is not evidence of full backend parity; parity is the Python suite plus CI PostgreSQL-backed readiness and Dev Container Compose smoke tests.
- Qualification entrypoints: `scripts/qualification/` (Rust/PostgreSQL, recovery, nginx, outbox worker, Supabase RLS/tenant hook, OpenAPI coverage), wired by `.github/workflows/`. CI also applies the full Alembic upgrade/downgrade/upgrade and verifies the head revision (`0026_supplier_advances_force_rls`); the recovery smoke compares restored vs source revision dynamically, so it needs no bump per new migration.
- PRs must record scope, affected contracts, migration impact, exact validation commands/results, tenant/security impact, rollback approach and remaining gaps; verify workflow status against the exact head SHA.

## Git and CI discipline

- `main` is protected by an active ruleset: PR required, **0 approvals**, required checks exactly `Rust compile and release build` + `Rust and PostgreSQL qualification`, no bypass actors (admins are bound too; direct pushes are rejected). Break-glass: temporarily set the ruleset to `disabled` via API/UI (audit-logged), make the emergency change, restore it.
- Core qualification triggers on PRs to `main`/`arima`, pushes to `main`/`arima`/`ci/fix-core-qualification-runner`, and merge groups — a green run on a stale head proves nothing for a new head.
- Sign commits (GPG). Use the GitHub `…@users.noreply.github.com` form for author/committer email: a private primary email triggers GH007 push rejection under email-privacy protection, and a signing key whose UID email differs from the commit email shows as Unverified (`bad_email`) on GitHub.
- Work in a clean worktree/branch off `origin/main`; stage explicit paths only and check `git diff --cached --stat` — never sweep unrelated dirty-tree changes into a remediation commit.
- `.github/workflows/*` are least-privilege by design: top-level `permissions: contents: read`, actions SHA-pinned, no `pull_request_target`, no `${{ }}` interpolation in `run:` steps, no `secrets.*` references (credentials are ephemeral/generated in-job). Keep it that way; repo workflow defaults are read-only too.
- Never embed literal private keys or tokens in tests/fixtures (a hardcoded RSA test key was removed for exactly this reason); generate ephemeral test credentials in-workflow instead.

## Constraints

- Financial and inventory writes must be tenant-scoped, permission-checked, idempotent, and audited in the same transaction; posted journals, stock movements, and audit records must remain immutable.
- Establish tenant context transaction-locally via `set_config('app.tenant_id', ...)`; do not use session-persistent tenant state with pooled connections.
- Outbox delivery is at-least-once: the destination must deduplicate on the `Idempotency-Key` / `X-Arima-Event-Id`; keep webhook credentials in the secret manager (`ARIMA_OUTBOX_WEBHOOK_SECRET`, at least 32 characters), never in `.devcontainer/.env`.
- The outbox worker is an independent Rust process; it reads only through the narrowly granted `arima_outbox_*` database functions and signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; it delivers at most eight events concurrently and its lease (default 60s, minimum 30s) must exceed the 10-second HTTP request timeout.
- Money/quantities use exact decimal (`NUMERIC`) arithmetic end-to-end; never float for ledger or stock values. SHA-256 hex digests that are compared or stored must stay zero-padded 64-char lowercase hex (`{:02x}` per byte) — encoding changes silently break idempotency replay and signed payload claims.

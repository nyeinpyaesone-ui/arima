# AGENTS.md — ARIMA Operations Platform

Compact repo guidance. Detailed rules live in `README*`, `docs/` (lifecycle/review: `docs/development/ENGINEERING-PLAYBOOK.md`), and global workspace standards (`~/.config/opencode/AGENTS.md`).

## Architecture (v0.1.0 MVP target)

- **Rust (Axum/Tokio/SQLx)** in `rust-api/` (crate `arima-api`, edition 2024) is the canonical backend; toolchain pinned by `rust-toolchain.toml` (1.100.1, rustfmt + clippy).
- One module per domain under `rust-api/src/`; `main.rs` = composition root. Outbox worker = `rust-api/src/bin/outbox-worker.rs`.
- `web/` (vanilla HTML/CSS/JS) embedded via `include_str!` in `main.rs`, served at `/app/` — **rebuild Rust after edits** (a test asserts asset linkage).
- `app/` (Python/FastAPI) = compatibility/parity reference until cutover gates pass. Root `Dockerfile` stays Python for production on Railway (`ARIMA Ops / production`).
- **Modular monolith only** — no services, broker, K8s, or frontend tree without accepted ADR. ADR-009/010 Accepted for v0.1.0; ADR-011 (K8s staging) uses inert placeholders.
- **PostgreSQL authoritative**. `migrations/` (Alembic) = single schema lineage (head `0026_supplier_advances_force_rls`). Never rename/reorder/edit applied revisions. `supabase/migrations/` = separate Supabase CLI lineage for auth/RLS — do not confuse or reapply hosted migrations.
- `api/openapi.yaml` = OpenAPI contract. Every `.route(...)` needs matching method+path+operation. Coverage script `scripts/qualification/check-openapi-coverage.sh` (needs python3) also fails if `operationId:` count < registered routes.
- SQLx 0.9: `sqlx::query` requires `SqlSafeStr` — dynamic SQL only via audited `sqlx::AssertSqlSafe(...)` with branch-selected identifiers, all values bound as parameters. Postgres-only (`default-features=false`; no `query!` macros).
- jsonwebtoken 12: exactly one crypto backend (`rust_crypto` here); `from_secret`/key constructors return `Result` — propagate, don't unwrap on production paths.

## Commands (run from repo root, use `--locked`)

```bash
# Rust fmt/clippy/test/build
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo test --manifest-path rust-api/Cargo.toml --locked <substring>  # single test filter
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker

# Qualification (need DB/env)
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh      # needs RUST_DATABASE_URL, psql, pg_isready
bash scripts/qualification/test-outbox-worker.sh          # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
MIGRATION_DATABASE_URL=... .venv/bin/alembic upgrade head

# Python parity (use .venv from bootstrap)
.venv/bin/ruff check app migrations tests
.venv/bin/pytest

# Dev Container workflow
bash scripts/arima-rust.sh setup     # credentials, DB, migrations, checks
bash scripts/arima-rust.sh build     # release binary
bash scripts/arima-rust.sh check     # fmt, clippy, DB-backed tests
bash scripts/arima-rust.sh up        # setup + build + start both APIs behind Nginx
bash scripts/arima-rust.sh logs      # follow API + Nginx logs
bash scripts/arima-rust.sh down      # stop, preserve PG volume
```

## Local Stack

- Requires Docker Engine + Compose v2. Bootstrap creates `.devcontainer/.env`.
- Host: `bash scripts/dev-env-setup.sh --generate-env-only` → open in Dev Container (`postCreateCommand` runs `--in-container`).
- Topology: 2 Rust API instances behind Nginx (least-conn, passive failover). API direct `127.0.0.1:8000`, Nginx `127.0.0.1:8080`. Both share PG (no per-process state). **Do not remove `arima-postgres-data` volume to reset.**
- Direct `cargo run` binds `PORT` (default 10000) → preview at `localhost:10000/app/` vs `localhost:8080/app/` via Compose/Nginx.
- Outbox worker = opt-in via `outbox` Compose profile; needs `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL` (HTTPS, no creds/query/fragment), `ARIMA_OUTBOX_WEBHOOK_SECRET` (≥32 chars).

## Route Mounting

- REST resources under `/api/v1`. Business routes declared **without** `/api/v1` in `.route(...)`; `main.rs` nests all business routers under `/api/v1`. Service routes (`/`, `/health/*`, `/app/*`, `/api/v1/me`) top-level. Preview registered as `/app/` but spec path = `/app` (no trailing slash).
- OpenAPI documents business paths **with** `/api/v1` prefix; coverage script accepts either.

## Environment

| Var | Purpose |
|-----|---------|
| `RUST_DATABASE_URL` (or `DATABASE_URL`) | Rust API DB |
| `MIGRATION_DATABASE_URL` | Alembic |
| `ARIMA_OUTBOX_DATABASE_URL` | Outbox worker |
| `ARIMA_DB_ADMIN_URL` | Rust DB-backed tests (admin) |
| `SUPABASE_URL` / `ARIMA_OIDC_ISSUER` | OIDC issuer |
| `ARIMA_OIDC_AUDIENCE` | OIDC audience (default `authenticated`) |
| `ARIMA_OIDC_TENANT_CLAIM` | Tenant claim (default `tenant_id`) |
| `PORT` | Bind port (default 10000) |

- API starts without OIDC; protected requests fail closed.
- Supabase tenant-claim hook (disabled locally): trusted admin provisions `public.arima_tenant_memberships` + `auth.users.raw_app_meta_data.active_tenant_id`; memberships keyed by `(auth_user_id, tenant_id)`, only `status='active'` selected; never use `user_metadata`; missing/malformed/suspended/revoked/unknown membership → token issuance fails closed. Hook emits only `tenant_id` (UUID); permissions resolved from API's DB after issuer/subject/tenant verification.

## Testing

- **Rust DB-backed tests panic (`NotPresent`) without env vars** — environment failure, not code failure.
  - Unit tests: `ARIMA_DB_ADMIN_URL`
  - Readiness/handler tests: `RUST_DATABASE_URL`
  - Outbox integration: `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`
  - `GET /health/ready` = `SELECT 1`; `GET /health/live` = no DB
- Passing Rust health/auth slice test ≠ full backend parity. Parity = Python suite + CI PG-backed readiness + Dev Container Compose smoke.
- Qualification entrypoints: `scripts/qualification/` (wired by `.github/workflows/`). CI applies full Alembic up/down/up, verifies head `0026_supplier_advances_force_rls`. Recovery smoke compares restored vs source revision dynamically.

## Git & CI Discipline

- `main` protected: PR required, **0 approvals**, required checks = `Rust compile and release build` + `Rust and PostgreSQL qualification`. No bypass actors (admins bound). Break-glass: disable ruleset via API/UI (audit-logged), change, restore.
- Core qualification triggers on PRs to `main`/`arima`, pushes to `main`/`arima`/`ci/fix-core-qualification-runner`, merge groups. Green run on stale head proves nothing for new head.
- **Sign commits (GPG)**. Use GitHub `…@users.noreply.github.com` for author/committer email — private primary email → GH007 push rejection; signing key UID email ≠ commit email → Unverified (`bad_email`).
- Work in clean worktree/branch off `origin/main`; stage explicit paths only; check `git diff --cached --stat` — never sweep unrelated changes.
- `.github/workflows/*`: least-privilege (`permissions: contents: read`), actions SHA-pinned, no `pull_request_target`, no `${{ }}` in `run:`, no `secrets.*` refs. Keep it that way.
- Never embed literal private keys/tokens in tests/fixtures; generate ephemeral credentials in-workflow.

## Constraints (Non-Negotiable)

- Financial/inventory writes: tenant-scoped, permission-checked, idempotent, audited **in same transaction**; posted journals, stock movements, audit records **immutable**.
- Tenant context: transaction-local via `set_config('app.tenant_id', ...)` — no session-persistent tenant state with pooled connections.
- Outbox delivery: at-least-once; destination dedupes on `Idempotency-Key` / `X-Arima-Event-Id`. Webhook credentials in secret manager (`ARIMA_OUTBOX_WEBHOOK_SECRET` ≥32 chars), never in `.devcontainer/.env`.
- Outbox worker: independent Rust process; reads via `arima_outbox_*` DB functions; signs short-lived HS256 JWT in `X-Arima-Delivery-Token`; max 8 concurrent deliveries; lease (default 60s, min 30s) > 10s HTTP timeout.
- Money/quantities: exact decimal (`NUMERIC`) end-to-end — **never float** for ledger/stock.
- SHA-256 hex digests: zero-padded 64-char lowercase hex (`{:02x}` per byte) — encoding changes silently break idempotency replay and signed payload claims.

## Key References

- `docs/architecture/ARIMA-TARGET-ARCHITECTURE.md` — target blueprint, boundaries, cutover gates
- `docs/architecture/repository-structure.md` — repo structure, module boundaries
- `docs/integration/API-CONTRACT.md` — Python-vs-Rust parity contract
- `docs/operations/environment-variables.md` — env/secret contract
- `docs/development/ENGINEERING-PLAYBOOK.md` — lifecycle/review procedure
- `docs/development/CODING-STANDARDS.md` — coding standards
- `docs/development/DEVELOPER-GUIDE.md` — developer guide
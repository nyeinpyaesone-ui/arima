# arima — Claude Code guide

> One-paragraph description: what this is, for whom, and the single source of truth
> for its core logic/data.

**arima** is a modular-monolith ERP operations platform (finance, procurement, inventory, treasury) with audit-grade tenant isolation, outbox-driven external delivery, and database-enforced AI tool boundaries. Canonical runtime is Rust (Axum/Tokio/SQLx) with Python/FastAPI parity; PostgreSQL is the authoritative store. **Read `PROJECT.md` first** for the full reference and code map. Don't explore blindly.

## Hard rules (must not bypass)

The non-negotiable principles live in **`CONSTITUTION.md`** — the single source, injected
into every ship phase and every reviewer. Read it first. Project-specific hard rules only:

- Financial/inventory writes are tenant-scoped, permission-checked, idempotent, audited in one transaction; posted journals, stock movements, audit records immutable.
- Tenant context is transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent with pooled connections.
- Outbox delivery is at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`.
- Money and quantities use exact `NUMERIC` end-to-end — never float for ledger/stock.
- SHA-256 hex digests are zero-padded 64-char lowercase (`{:02x}` per byte); encoding changes silently break replay and signed claims.
- AI boundary is app-layer only: one allowlisted read-only tool (`procurement.search_suppliers`, permission `procurement.suppliers.read`) exposed through AI agent runs and the read-only MCP endpoint (`POST /api/v1/mcp`); tenant/actor always from verified caller token; `ai_tools::execute_read_tool` remains the single audited execution path. No mutating MCP tools.
- SQLx parameterized queries only; dynamic SQL uses audited `AssertSqlSafe` with branch-selected identifiers and bound values.
- `jsonwebtoken` key constructors return `Result` — propagate, do not `unwrap` on production paths.
- Modular monolith only: no new service, broker, frontend build tree, or second migration system without an accepted ADR.

## Stack

| Layer | Choice |
|---|---|
| App / server | Rust (Axum 0.8, Tokio 1, SQLx 0.9 Postgres-only) + Python/FastAPI parity |
| Language / runtime | Rust 1.100.1 (edition 2024), Python 3.12 |
| Storage | PostgreSQL 17 (Alembic migrations, forced RLS, NUMERIC for money) |
| Frontend | Vanilla HTML/CSS/JS embedded via `include_str!` served at `/app/` |
| Proxy / host (prod) | Nginx + systemd (staging: k8s staging namespace, no prod k8s in repo) |
| Auth / billing | OIDC (external provider), short-lived access tokens, no built-in billing |

## Code map

- `rust-api/src/main.rs` — composition root, routes, middleware, AppState
- `rust-api/src/bin/outbox-worker.rs` — separate binary for outbox delivery (health on :10001)
- `rust-api/src/finance_reports.rs` — aging reports (REPEATABLE READ, pagination)
- `rust-api/src/ai_tools.rs` — AI tool execution (single audited path)
- `rust-api/src/domain.rs` — authorization, tenant context, error mapping
- `migrations/versions/` — Alembic migration lineage (head: 0039_ai_read_role)
- `app/` — Python/FastAPI parity runtime (Dockerfile builds this)
- `web/` — embedded static assets (rebuild Rust after edits)
- `integrations/php-client/` — independent PHP 8.5 Composer package
- `scripts/db/` — grant/verify/rls-audit SQL scripts
- `scripts/qualification/` — disposable DB test scripts
- `k8s/staging/` — staging k8s manifests (manual dispatch only)
- `supabase/` — separate auth/RLS lineage (not Alembic)

## Verification (run after changes)

```
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
bash scripts/qualification/check-openapi-coverage.sh
bash scripts/qualification/run-rust-qualification.sh             # needs RUST_DATABASE_URL as arima_runtime
bash scripts/qualification/test-outbox-worker.sh                 # needs ARIMA_DB_ADMIN_URL + ARIMA_OUTBOX_DATABASE_URL
.venv/bin/ruff check app migrations tests
.venv/bin/pytest
(cd integrations/php-client && composer update && composer install && composer test)
```

## Gotchas

- Rust crate is bin-only (no lib target) — `clippy -D warnings` fails on unused `pub` items; use `#[allow(dead_code)]` on tested not-yet-wired scaffolding.
- `/metrics` is unauthenticated/internal-only — any public ingress must explicitly exclude it.
- Hosted Postgres TLS: `sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt` required; never downgrade to `require`/`prefer`.
- `ARIMA_REQUIRE_OUTBOX_TEST=1` turns outbox test skips into failures; `ARIMA_REQUIRE_DB_TESTS=1` for Python DB tests.
- Idempotency pruning is operator-only via `public.arima_prune_idempotency_keys` (no scheduler).
- Dead-letter replay uses `scripts/operations/requeue-outbox-dead-letter.sh`.

## Pipeline state

Current phase: **7 Provision** (blocked on 11 owner infrastructure inputs). See `ROADMAP.md` for Next and `progress.md` for the dated changelog. Managed with the `ship` plugin pipeline.
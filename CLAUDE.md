# ARIMA — Claude Code guide

ARIMA is a multi-tenant ERP operations platform (procurement, inventory, sales/fulfillment, POS,
finance/treasury, manufacturing, HR, CRM) built as a Rust/Axum modular monolith with PostgreSQL
as the authoritative store and a Python/FastAPI compatibility runtime awaiting roadmap-gated
cutover. The roadmap owns delivery status; ADRs and `docs/software/architecture/` own boundaries.

**Read `PROJECT.md` first** for the full reference and code map. Don't explore blindly.

## Hard rules (must not bypass)

The non-negotiable principles live in **`CONSTITUTION.md`** — the single source, injected
into every ship phase and every reviewer. Read it first. Project-specific hard rules only:

- PostgreSQL is authoritative; Alembic is the single migration lineage; Redis is optional and never truth.
- Exact `NUMERIC` for money/rates/stock; never floating-point for authoritative amounts.
- Forced RLS + transaction-local tenant context; runtime roles stay non-owner `NOBYPASSRLS`; fail-closed authorization.
- No transaction across a network call; outbox events commit with the business transaction and deliver at least once.
- Fourteen business modules own their files, tables, permissions, events and tests (`docs/software/architecture/module-ownership.md`); never write another module's tables directly.
- Four containers only — Rust Core, PostgreSQL, outbox worker, frontend; never one container per module.

## Stack

| Layer | Choice |
|---|---|
| App / server | Rust 1.100.1, Axum 0.8, Tokio, SQLx 0.9 (PostgreSQL) |
| Language / runtime | Rust (bin-only `arima-api` crate); Python 3.12.16 FastAPI compatibility runtime |
| Storage | PostgreSQL (Alembic migrations); optional non-authoritative Redis |
| Frontend | Vanilla HTML/CSS/JS `web/`, separate nginx 1.30.8-alpine container (ADR-017) |
| Proxy / host (prod) | Railway production currently runs Python compatibility runtime; Rust target containerized on Railway dev/Kubernetes staging (gated) |
| Auth / billing | OIDC/JWKS + server RBAC/RLS; no billing system |

## Code map

- `rust-api/src/main.rs` — composition root, service routes, 27 module routers merged once under `/api/v1`.
- `rust-api/src/domain.rs` — shared DB guard, tenant context, authorization, audit, idempotency primitives.
- `rust-api/src/auth.rs` — OIDC/JWKS verification and principal/tenant resolution.
- `rust-api/src/` module files — business modules mapped per file/table in `docs/software/architecture/module-ownership.md`.
- `rust-api/src/bin/outbox-worker.rs` — separate leased outbox delivery worker.
- `web/` — browser preview, `web/Dockerfile`, `web/nginx.conf.template`.
- `migrations/versions/` — single Alembic lineage (39 revisions, head `0038_erp_crm_mfg_ext`).
- `api/openapi.yaml` — OpenAPI 3.1 contract; coverage checked by `scripts/qualification/check-openapi-coverage.sh`.
- `docs/software/architecture/adr/` — ADRs including ADR-018 (fourteen modules/layers/four containers).
- `.ship/` — ship pipeline state/artifacts; never hand-edit gate fields.

## Verification (run after changes)

```
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
bash scripts/qualification/check-openapi-coverage.sh
python3 scripts/qualification/validate-openapi.py
.venv/bin/ruff check app migrations tests && .venv/bin/pytest
```

DB-backed cargo/pytest/qualification requires `RUST_DATABASE_URL`, `ARIMA_DB_ADMIN_URL` (and
outbox URL for worker tests); run in CI or an authorized remote environment when local
PostgreSQL/Docker is unavailable. Skipped tests are not passing evidence.

## Gotchas

- Never use `--no-verify`; fix pre-commit hook findings instead.
- `scripts/qualification/check-openapi-coverage.sh` scans every `.route("...")` literal including tests — never add fake routes in tests; use `.fallback()`.
- Route method+path registration must be once-only across merged routers (duplicates clash at startup).
- `web/` assets are embedded in Rust via `include_str!`; rebuild/retest Rust after edits and rebuild the separate frontend image after `web/` or nginx template edits.
- Version bumps require matching `rust-api/Cargo.toml` and `api/openapi.yaml` `info.version`.
- Migration additions must preserve single Alembic head, tested downgrade, forced RLS and grants; export `ARIMA_DB_RUNTIME_USER` where migrations require it.
- Never hand-edit `.ship/state.yml`; use `scripts/gate_check.py` transitions and owner sign-off.

## Pipeline state

Current phase: **8 Deploy** (phase 7 provision completed; phase 8 in progress with checks recorded,
owner sign-off pending). See `.ship/state.yml` for authoritative gate state, `ROADMAP.md` for
Next and `progress.md` for the dated changelog. Managed with the `ship` plugin pipeline.

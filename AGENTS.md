# AGENTS.md — ARIMA Operations Platform

Compact, high-signal instructions for agents working in this repo. `README.md` is orientation; `docs/agents/` owns engineering policy; `docs/software/user/` is end-user guidance. Keep this file stable: volatile facts (toolchain versions, migration head) are referenced, not duplicated, so routine changes don't churn it.

## Canonical stack (modular monolith)

- `rust-api/` — bin-only Axum crate `arima-api` v0.1.0 (`publish = false`). Canonical backend. `rust-api/src/bin/outbox-worker.rs` is a separate binary built by root `Dockerfile.outbox-worker`.
- `app/` — Python/FastAPI v1.0.0 parity runtime, cutover roadmap-gated.
- `web/` — vanilla HTML/CSS/JS embedded with `include_str!`, served at `/app/`.
- PostgreSQL is authoritative; Alembic `migrations/` is the single schema lineage. SQLx is the Rust data-access layer — not a second migration system. Do not add SQLx migrations.

## Local development

All commands run from the repo root. The Dev Container stacks app-1/app-2/nginx behind PostgreSQL 17; `.devcontainer/.env` is gitignored and created by `scripts/dev-env-setup.sh --generate-env-only`.

```
bash scripts/arima-rust.sh up     # setup + build + start both API instances (8080/app, 8000/app-1, readiness 8080/health/ready)
bash scripts/arima-rust.sh check  # cargo fmt --check && clippy -D warnings && cargo test (DB-backed)
bash scripts/arima-rust.sh down   # stop API+nginx, preserve postgres volume
bash scripts/arima-rust.sh logs   # follow app-1/app-2/nginx logs
```

`check` runs inside `app-1` via Compose and needs `RUST_DATABASE_URL`. DB-backed `cargo test` fails closed when required DB env is missing: `RUST_DATABASE_URL` for readiness/handler tests, `ARIMA_DB_ADMIN_URL` for direct-DB fixtures, `ARIMA_OUTBOX_DATABASE_URL` for outbox tests. Pytest DB tests skip without DB env; `ARIMA_REQUIRE_DB_TESTS=1` / `ARIMA_REQUIRE_OUTBOX_TEST=1` turns skips into failures. Qualification: `scripts/qualification/run-rust-qualification.sh` (needs `RUST_DATABASE_URL`, `cargo`, `psql`, `pg_isready`).

`arima-rust.sh` auto-detects Docker Compose v2, then Podman; force with `ARIMA_CONTAINER_RUNTIME=docker|podman`. Never publish PostgreSQL on a public interface; never put admin/migrator credentials in the API container; never commit `.devcontainer/.env` (unique local credentials, regenerate with `--generate-env-only`); do not remove the `arima-postgres-data` volume (destroys local DB state).

## Testing & quality

- `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`
- `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features` (DB-backed; see prerequisites above)
- `.venv/bin/ruff check app migrations tests` and `.venv/bin/pytest` (`testpaths = ["tests"]`, `pythonpath = ["."]`, ruff line-length 100)

`cargo test` / `cargo clippy` require `--locked`. The crate is bin-only: not-yet-wired public scaffolding needs `#[allow(dead_code)]` plus tests. Run a single Rust test with `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- <name-substring>`; run a single Python test with `.venv/bin/pytest <node-id>` (e.g. `tests/test_health.py::test_liveness_endpoint`). Build the separate outbox-worker binary with `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker`.

## Data fetching & network boundaries

- Frontend business calls go through `procurementRequest()` in `web/app.js` (Bearer token, automatic `Idempotency-Key` on mutations, 12s timeout, `/api/v1` prefix). Do not add raw `fetch()` for business endpoints; direct `fetch` only for health, `/app/config.json`, OIDC discovery/token.
- Rust outbound HTTP (JWKS `auth.rs`, `ai_provider.rs`, outbox delivery) uses bounded `reqwest` clients: explicit timeout + `redirect(Policy::none())`.
- Never hold a DB transaction across a network call: token/JWKS verification completes before `pool.begin()`; AI provider calls happen after commit; outbox claim commits before HTTP delivery.

## OpenCode commands & permissions

`opencode.json` defines `/arima-check`, `/arima-qualify`, `/arima-review` and loads `docs/agents/CODING-STANDARDS.md` as instructions. Permissions: `git push *` = ask (agent cannot push without user), `cargo publish *` = deny. `gh workflow run *`, `gh pr merge *`, `docker compose down *`, `rm -rf *` = ask.

## CI

GitHub-hosted `ubuntu-24.04` with digest-pinned Postgres:17 + Redis:7.4 service containers. Main workflow: `.github/workflows/arima-core-qualification.yml`. Others: `rust-clippy.yml`, `secret-scan.yml`, `dockerhub-publish.yml`, `kubernetes-staging-manifest-validation.yml`, `php-integration.yml`, `redis-qualification.yml`, `release.yml`, `hadolint.yml`, `security-scans.yml`, `dependency-security.yml`. Staging deploy target is Kubernetes (ADR-011, ADR-014); `.ship/` owns gate state — never hand-edit gate fields.

## Non-negotiable constraints

Exact `NUMERIC` for money/rates/stock/payroll; zero-padded SHA-256 hex digests (`{:02x}` per byte, 64 lowercase chars); tenant scope + transaction-local tenant context; at-least-once outbox delivery; audit on sensitive mutations/privileged reads; fail-closed authorization; no floating-point for money.

## Key references

`docs/agents/CODING-STANDARDS.md`, `docs/agents/DEVELOPER-GUIDE.md`, `docs/agents/local-runtime.md`, `docs/agents/ENGINEERING-PLAYBOOK.md`, `docs/software/operations/environment-variables.md`, `docs/software/operations/github-actions.md`, `docs/software/integration/API-CONTRACT.md`, `docs/software/operations/outbox-worker.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.

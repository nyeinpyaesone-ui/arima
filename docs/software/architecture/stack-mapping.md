# Tech Stack Mapping — ARIMA Operations Platform

- **Status:** mapping of the requested tech stack onto the current `arima` repository (evidence refreshed 2026-12-31 on `origin/main` @ `2947f772`; aligned to ADR-017 and ADR-018)
- **Scope:** each requested stack element → the `arima` component that satisfies it; plus the typical development flow (5 steps).
- **This is a mapping, not a decision record.** Architecture decisions and ADRs remain owned by `docs/software/architecture/` (source-of-truth order in root `AGENTS.md`).

## How to read

Evidence was measured on `origin/main` @ `2947f772` with `grep`/`find`/`ls`, a YAML path/operation scan of `api/openapi.yaml`, migration table extraction and `scripts/qualification/check-openapi-coverage.sh`.

## 1. Front-end (HTML, CSS, JavaScript; suitable for a Rust framework)

| Requested element | arima component | Evidence |
|---|---|---|
| HTML pages | `web/index.html` | Single document shell (nav, workspace header; 14 views: overview, sales, pos, procurement, finance, treasury, inventory, manufacturing, people, customers, integrations, reports, settings, ai) |
| Styles | `web/styles.css` | Linked from `web/index.html` |
| JavaScript | `web/app.js` | Vanilla JS — no framework, no bundler, no TypeScript |
| Served in deployment | `web/Dockerfile` (nginx frontend container, ADR-017) | Separate frontend container serves `web/` at `/app/`, redirects `/` to `/app/`, exposes `/healthz` and proxies `/api/`, `/health/`, `/app/config.json` to `ARIMA_API_UPSTREAM`; local dev still uses the Rust API preview routes embedding `/app/`, `/app/styles.css`, `/app/app.js` with `include_str!` |
| Rust framework for the front-end | none | The browser front-end consumes the JSON REST API; the Rust binary embeds the static assets (no WASM/Leptos/Yew/Dioxus frontend in the repo) |
| Navigation pattern | `web/index.html` + `web/app.js` | SPA-style single page: 14 `data-view` nav buttons switch screens client-side via `navigate()`; no server-side page templates beyond the static shell |

Front-end ↔ back-end behavior (`web/app.js`):

- `procurementRequest()` sends `Accept: application/json`, `Authorization: Bearer <OIDC access token>`, `Content-Type: application/json` for JSON bodies, adds `Idempotency-Key` automatically on mutations, and prefixes the API base with `/api/v1`.
- Browser sign-in uses OIDC Authorization Code + PKCE in a popup when `/app/config.json` provides `issuer` and `client_id`; the access token, PKCE verifier, and state live only in page memory, with a paste-token field as fallback. There is no production-grade login/session lifecycle (preview limitation).

## 2. Back-end (business logic, authentication, permissions, integrations; RUST)

| Requested element | arima component | Evidence |
|---|---|---|
| Rust HTTP framework | `rust-api/` (bin-only Axum crate `arima-api`, `publish = false`) | `rust-api/Cargo.toml`: axum 0.8, tokio 1, serde/serde_json, jsonwebtoken 12 (`rust_crypto` backend), sqlx 0.9 (postgres), reqwest 0.12 |
| Business logic modules | `rust-api/src/` domain modules mapped to the 14 modules in `docs/software/architecture/module-ownership.md` (Identity, Organization, Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing, HR, CRM, Reporting, Integrations, Audit) | 27 modules define `fn routes()`; ADR-018 target keeps four logical layers and fourteen owned modules |
| Authentication | `rust-api/src/auth.rs` | OIDC/JWKS: `AuthError::{Configuration, InvalidToken, Database}`, `fetch_jwks`; bearer tokens via `Authorization` |
| Permissions / RBAC | `rust-api/src/domain.rs` | `authorize`, `require_principal`, `authorize_principal` (permission match or `admin:*`); fail-closed 401/403 |
| Tenant scope + transaction-local tenant | `rust-api/src/domain.rs` (`set_tenant`, `begin_tenant`, `begin_tenant_detailed`) | `set_config('app.tenant_id', ...)`; DB-side isolation via RLS (`0002_tenant_rls.py`, `0026_supplier_advances_force_rls.py`) and tenant keys |
| Idempotency | `rust-api/src/domain.rs` (`idempotency_key`, `require_idempotency_key`, `claim_idempotency_or_replay`, `IdempotencyResult::{New, Replay}`) | Header validation per `api/openapi.yaml`; claim/replay semantics |
| Audit | `rust-api/src/domain.rs` (`audit`) | Audit on sensitive mutations/privileged reads |
| Outbox (durable integration) | `rust-api/src/erp_extensions.rs`, `human_rs.rs`, `manufacturing.rs`, `sales_crm.rs` (`enqueue_outbox`), `rust-api/src/bin/outbox-worker.rs` | 13 unversioned event types from 4 producer modules; at-least-once delivery; claim/ack/fail run through SECURITY DEFINER functions (`0020_outbox_worker.py`); versioned `.v1` registry is the approved first slice (unmerged) |
| Inbound webhooks | none in v0.1.0 (contract only) | The contract is defined in `docs/software/integration/webhook-receiver-contract.md`; there is no production inbound receiver service (ADR-015 scope) |
| OIDC provider integration | `rust-api/src/auth.rs` + env config | `ARIMA_OIDC_ISSUER` / `ARIMA_OIDC_AUDIENCE`; JWKS fetched from `ARIMA_OIDC_JWKS_URL` when set, otherwise from issuer `/.well-known/openid-configuration`; JWKS URL origin must match the issuer |
| Bounded outbound HTTP | reqwest clients in `rust-api/src/` (auth, AI provider, outbox delivery) | Explicit timeout + `redirect(Policy::none())` per repo rules |
| PHP client integration | `integrations/php-client/`, `.github/workflows/php-integration.yml` | PHP client package + CI workflow |
| Python parity runtime (cutover roadmap-gated) | `app/` | `main.py`, `auth.py`, `database.py`, `dependencies.py`, `finance.py`, `inventory.py`, `models.py`, `tenant_context.py`, `transaction_support.py` |

## 3. Database (SQL or NoSQL, suitable for RUST)

| Requested element | arima component | Evidence |
|---|---|---|
| SQL database | PostgreSQL (authoritative) | No other primary store |
| Schema migrations | `migrations/versions/` | 39 Alembic revisions, single head `0038_erp_crm_mfg_ext`; 88 application tables mapped to owners in `module-ownership.md`; Alembic is the single schema lineage (no SQLx migrations) |
| Rust data access | `sqlx` 0.9 (postgres, tokio runtime, rustls) in `rust-api/Cargo.toml`; `rust-api/src/db.rs` bounded PgPool helpers (max_connections=10, acquire_timeout=5s) | `db.rs` documents that it is scaffolding; the composition root creates the pool inline in `main.rs` |
| Tenant isolation at DB | tenant keys, RLS migrations, runtime role grants | `scripts/db/grant-runtime-privileges.sql`, `scripts/db/verify-runtime-security.sql`; transaction-local tenant via `set_config` |
| NoSQL | none | Redis is optional and cache/coordination-only (non-authoritative), per `docs/software/operations/redis-best-practices.md`; not wired into Rust dependencies |

## 4. APIs & data formats (REST, GraphQL, WebSockets; typically JSON)

| Requested element | arima component | Evidence |
|---|---|---|
| REST | `api/openapi.yaml` + Axum routes | 137 path keys, 189 operations; `check-openapi-coverage.sh` matches 187 implemented operations to 188 routes (2 contract-only `/api/v1/accounts` operations excluded) |
| JSON | serde/serde_json; OpenAPI `application/json` content | Handlers return `Json(...)`; web front-end sends `Accept: application/json` |
| GraphQL | none | No `graphql` references in `rust-api/src` |
| WebSockets | none | No WebSocket wiring in `rust-api/src` or `app/`; Axum serves REST/JSON only |
| Route nesting rule | `rust-api/src/main.rs` | Business routes omit `/api/v1` in `.route(...)` and are nested under `/api/v1` by `main.rs`; service routes (`/`, `/robots.txt`, `/health/*`, `/app/*`, `/api/v1/me`, `/metrics`) are top-level |

## 5. Hosting, DevOps & security (deployment pipelines, caching, env secrets, access controls)

| Requested element | arima component | Evidence |
|---|---|---|
| Containers | `Dockerfile` (Python compatibility API), `rust-api/Dockerfile` (Rust Core `arima-api`), `Dockerfile.outbox-worker` (Rust outbox worker), `web/Dockerfile` (nginx frontend, ADR-017) | 4 runtime images on the target four-container topology (Rust Core, PostgreSQL, outbox worker, frontend) plus `.devcontainer/Dockerfile` for development |
| Dev stack | `.devcontainer/compose.yaml` (app-1, app-2, nginx, db; optional `outbox-worker` under `outbox` profile, `redis` under `redis` profile) | Compose topology |
| Edge routing | `nginx/default.conf` (+ digest-pinned `nginx:1.30.8-alpine` in compose) | Load balancer config |
| Kubernetes staging | `k8s/staging/` (api.yaml, outbox-worker.yaml, namespace.yaml, kustomization.yaml, backup-cronjob.yaml, network-policy.yaml, worker-config.yaml) | 7 manifests; frontend manifest not yet added |
| CI pipelines | `.github/workflows/` (15 files after adding `ci.yml`: arima-core-qualification, ci, claude-code-review, claude, dependency-security, dockerhub-publish, kubernetes-staging-manifest-validation, php-integration, redis-qualification, release, reusable-container-publish, reusable-container-publish-dockerhub, rust-clippy, secret-scan, security-scans) | Workflow inventory in `docs/software/operations/github-actions.md` |
| Caching | Redis (optional; compose `redis` profile) | Cache/coordination only, non-authoritative, not wired into Rust dependencies; `docs/software/operations/redis-best-practices.md` |
| Env secrets | env-var config (e.g. `ARIMA_*`, `RUST_DATABASE_URL`, `DATABASE_URL`), `.devcontainer/.env` gitignored, `docs/software/operations/environment-variables.md`; gitleaks pre-commit hook + `secret-scan.yml` | Secret-handling rules |
| Access controls | RBAC (permission checks), tenant isolation (RLS, tenant keys, transaction-local tenant), idempotency claims, audit, SECURITY DEFINER for outbox claim/ack/fail | `rust-api/src/domain.rs`, `migrations/`, `scripts/db/` |
| Observability | `rust-api/src/observability.rs` (structured request logging, bounded Prometheus-safe metrics), `rust-api/src/logging.rs`, `/metrics` route | `docs/software/operations/monitoring-template.md` |

## Typical development flow (5 steps)

| Step | Question | arima evidence |
|---|---|---|
| 1. Requirements & workflow analysis | Who enters data, approval steps, roles | `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md`, `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, root `AGENTS.md` |
| 2. Design & prototyping | Plan screens, navigation, user flows | `web/` (HTML/CSS/JS preview), `api/openapi.yaml`, `nginx/default.conf` |
| 3. Implementation | Build front-end, back-end, DB schema, APIs | `rust-api/`, `app/`, `migrations/`, `rust-api/src/bin/outbox-worker.rs` |
| 4. Testing & migration | Verify behavior, security, imported data | 15 CI workflows, `scripts/qualification/*`, Rust unit/DB-backed tests (34 `rust-api/src` files with inline tests plus `rust-api/tests/outbox_worker.rs`), pytest suite (`tests/`: auth, health, finance, inventory, RLS, OpenAPI contract, migration lineage, webhook contract), OpenAPI coverage check (`scripts/qualification/check-openapi-coverage.sh`); no browser E2E/cross-browser suite yet |
| 5. Deployment & maintenance | Launch, iterate, patch, monitor | `Dockerfile`, `rust-api/Dockerfile`, `Dockerfile.outbox-worker`, `web/Dockerfile`, `.devcontainer/compose.yaml`, `k8s/staging/`, release/dockerhub-publish workflows, `/metrics`, outbox dead-letter requeue script |

## Measured stack facts (summary)

- Rust backend: 45 `.rs` files under `rust-api/src/` (including submodules and `bin/outbox-worker.rs`); 27 route modules (`fn routes()`); bin-only crate `arima-api` (`publish = false`).
- Front-end: `web/index.html`, `web/app.js`, `web/styles.css` (+ `web/README.md`); vanilla HTML/CSS/JS, no framework/build step.
- API contract: `api/openapi.yaml` — 137 path keys, 189 operations, 2 contract-only.
- Database: 39 Alembic revisions, single head `0038_erp_crm_mfg_ext`; 88 application tables mapped to module owners.
- CI: 15 workflow files; runtime images: 4 Dockerfiles (`Dockerfile`, `rust-api/Dockerfile`, `Dockerfile.outbox-worker`, `web/Dockerfile`, plus `.devcontainer/Dockerfile`); k8s staging manifests: 7.
- Outbox: 13 unversioned event types from 4 producer modules.

## Known gaps (current state, per roadmap)

- Code presence + unit tests ≠ qualification; exact-head CI (`arima-core-qualification.yml`) is the gate.
- POS/payments/GL reconciliation capabilities are only partially verified (see `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`).
- Phase 5/6 qualification (worker/API image builds, staging, recovery evidence) is not run on this head.
- No GraphQL or WebSocket implementation.
- No Rust front-end framework; the front-end is static HTML/CSS/JS served by the separate nginx frontend container in deployment (ADR-017) and embedded in the Rust binary for local development only.
- `rust-api/src/db.rs` pool helpers are scaffolding (not wired into `main.rs`).
- No browser E2E/cross-browser test suite; the front-end preview is covered by Rust unit tests and CI qualification, not browser automation.
- Browser auth is preview-only (in-memory OIDC PKCE or paste-token); no production login/session lifecycle.
- Direct cross-module table writes and unversioned events remain gaps against ADR-018 module ownership; see `module-ownership.md`.

## Related documents

- `docs/software/architecture/repository-structure.md` — repository layout and naming conventions.
- `docs/software/architecture/ARIMA-TARGET-ARCHITECTURE.md` — target architecture boundaries.
- `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` and `module-ownership.md` — fourteen-module layered mapping and ownership.
- `docs/software/integration/ERP-DOMAIN-REQUIREMENTS.md` — enterprise domain requirements.
- `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` — MVP scope, implementation order and status.

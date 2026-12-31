# ARIMA — Project Reference

> **ARIMA** is a multi-tenant ERP operations platform connecting procurement, inventory, sales, fulfillment, POS and finance on a Rust/Axum modular monolith with PostgreSQL.
> **Live:** Railway development deployment (`arima-api-development.up.railway.app`); production remains on the Python compatibility runtime pending cutover gates. **Version:** 0.2.0 (MVP target). **Owner:** ARIMA repository owner.

## 1. What it is & positioning
- **Problem it solves:** operators of multi-branch, multi-warehouse businesses run procurement, stock, sales, POS and finance in disconnected spreadsheets and tools, so stock and ledger truth drift and audits are manual.
- **ICP (who it's for):** small-to-mid-market distributors, retailers and light manufacturers (initial MMK currency context) plus implementation/engineering teams operating the platform.
- **Category:** modular ERP / business operations platform.
- **Differentiators:** one modular monolith with fourteen owned business modules and a four-container topology; exact `NUMERIC` accounting, forced RLS and same-transaction audit/idempotency; OpenAPI contract with qualification CI and transactional outbox.
- **Honest limits:** v0.2.0 in progress; several modules are partial (no payroll, fixed assets, tax engine, costing, picking, CRM analytics); browser client is a static preview; production still runs the Python compatibility runtime; staging is not approved for production traffic.

## 2. Tech stack
| Layer | Choice |
|---|---|
| Rust Core | Axum 0.8, Tokio, SQLx 0.9 (PostgreSQL), Serde, `jsonwebtoken` 12 (`rust_crypto`), `reqwest` 0.12, tracing; bin-only crate `arima-api` |
| Python compatibility runtime | FastAPI parity implementation in `app/`; root `Dockerfile`; retained until cutover gates |
| Database | PostgreSQL (authoritative), Alembic single lineage, SQLx data access |
| Frontend | Dependency-free HTML/CSS/JS in `web/`; embedded in Rust API for local dev; separate nginx 1.30.8-alpine container (`web/Dockerfile`, ADR-017) |
| Outbox worker | Separate Rust binary `rust-api/src/bin/outbox-worker.rs`; leased delivery via `SECURITY DEFINER` functions |
| Optional cache | Redis, non-authoritative cache/coordination only |

## 3. Repository layout
```
rust-api/        Rust Core crate (src/*.rs modules, src/bin/outbox-worker.rs, Dockerfile, Cargo.lock)
app/             Python/FastAPI compatibility runtime (cutover roadmap-gated)
web/             Static browser preview + separate frontend Dockerfile and nginx template
api/openapi.yaml OpenAPI 3.1 HTTP contract
migrations/      Alembic application schema (39 revisions, head 0038_erp_crm_mfg_ext)
tests/           Python parity, API, tenant/RLS, migration and contract tests
scripts/         dev bootstrap, db grants/verification, CI and qualification scripts
docs/            agents/, software/{architecture,integration,operations,user,examples}, superpowers/
.github/         workflows, security exceptions and Trivy ignore file
.devcontainer/   local Compose stack (app-1/app-2, nginx, db, optional worker/redis)
k8s/staging/     intentionally non-deployable staging manifests with digest placeholders
nginx/           local reverse-proxy configuration
```

## 4. Core engine / logic
- **Module ownership:** fourteen modules (Identity, Organization, Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing, HR, CRM, Reporting, Integrations, Audit) per ADR-018; ownership map in `docs/software/architecture/module-ownership.md`.
- **Request transaction pattern:** handler validates auth/permission and `Idempotency-Key`, opens one PostgreSQL transaction with `set_config('app.tenant_id', ..., true)`, claims idempotency, executes the business mutation, writes same-transaction audit and outbox rows where applicable, completes idempotency, commits.
- **Financial/stock integrity:** exact `NUMERIC(20,4)` amounts and quantities, immutable posted documents/journals/movements, explicit reversal/adjustment instead of destructive edits.
- **Outbox:** `integration_outbox` written in the business transaction; separate worker claims/acks/fails through granted database functions and delivers HS-JWT-signed webhooks at least once.

## 5. Lifecycle / main flow
1. Browser calls `/api/v1/...` through the frontend container's same-origin proxy (or directly in local dev) using `procurementRequest()`, adding `Authorization: Bearer` and `Idempotency-Key` on mutations.
2. Rust API validates OIDC JWT/JWKS, maps the principal to tenant and permissions, and rejects missing/unauthorized states fail-closed.
3. Handler runs the transactional use case; domain constraints and forced RLS enforce invariants.
4. Audit event, idempotency result and outbox event commit atomically with the business change.
5. Outbox worker delivers pending events with retries and dead-letter handling; operators can requeue dead letters through the audited API/script.

## 6. Data model
| Table family | Purpose |
|---|---|
| Identity/platform | `tenants`, `users`, `user_identities`, `roles`, `permissions`, `user_roles`, `role_permissions`, `idempotency_keys` |
| Finance/treasury | accounts, periods, journals/lines, supplier invoices/payments/advances, customer receipts/allocations, bank accounts/statements/reconciliations, budgets/encumbrances, dunning, customer promises, AP controls |
| Sales/Procurement | sales orders/invoices/shipments/returns and purchase orders/goods receipts/purchase returns with line tables; suppliers, customers |
| Inventory/Warehouse | items, balances, movements, reservations, transfers, adjustments, cycle counts, UOM/conversions, warehouses |
| POS | registers, sessions, sales/lines, tenders, cash movements |
| Manufacturing/HR/CRM | BOMs/lines, work orders, production runs, machine status; employees, attendance, departments; CRM leads/contacts/opportunities/campaigns |
| Platform/integration | `audit_events`, `integration_outbox`, `integration_outbox_tenants`, `ai_agent_runs`, `operational_documents` |

All tenant-owned tables use forced RLS and tenant-aware keys/FKs; runtime roles are non-owner `NOBYPASSRLS`. Total: 88 application tables.

## 7. Routes & API
- **Public / indexable:** `/`, `/robots.txt`, `/health/startup`, `/health/live`, `/health/ready`, `/metrics` (internal metrics endpoint).
- **App / preview:** `/app/`, `/app/styles.css`, `/app/app.js`, `/app/config.json` (static preview and public OIDC config).
- **Authenticated business API:** `/api/v1/...` resources across accounting/finance/treasury, sales/fulfillment, procurement, inventory/warehouse, POS, CRM, manufacturing, people, integrations/outbox and AI runs (OpenAPI 3.1 in `api/openapi.yaml`).
- **Admin / operator:** outbox dead-letter replay via API permission `integrations.outbox.reconcile`; database idempotency pruning via operator-only SQL function; no unauthenticated admin routes.
- **Webhooks:** outbound signed webhook delivery from the outbox worker; inbound receiver is contract-only (ADR-015).

## 8. Auth, plans, quotas, billing
- **Authentication:** OIDC Authorization Code + PKCE for browser preview (client id in `/app/config.json`, token held in memory) or Bearer access token; Rust verifies issuer/audience/signature/expiry and maps the tenant via trusted claim plus database records.
- **Authorization:** server-side RBAC permission codes enforced in-transaction; tenant isolation via transaction-local tenant context plus forced PostgreSQL RLS.
- **Plans/quotas/billing:** no billing or subscription system exists; ARIMA is currently an internal/self-hosted platform, not a metered SaaS.

## 9. Security posture
- Separate migration-owner, runtime and outbox-worker database roles; runtime roles are non-superuser and `NOBYPASSRLS`.
- No secrets in source: `.env`/`.devcontainer/.env` gitignored; gitleaks pre-commit hook plus checksum-pinned full-history secret scan.
- Parameterized SQL via SQLx (dynamic identifiers are branch-selected and `AssertSqlSafe`); no SQL error text returned to clients.
- Bounded outbound HTTP clients with timeouts and redirects disabled; OIDC/JWKS verification completes before transactions; no transaction held across network calls.
- AI boundary is proposal-only with allowlisted read-only tool access and server-assigned provenance; no direct write API.
- Security scans (`cargo audit`, Trivy images) fail on HIGH/CRITICAL unless a time-bound documented exception exists.

## 10. Deployment & operations
| | Local (dev) | Staging | Production |
|---|---|---|---|
| Host | Docker/Podman Compose stack | Kubernetes manifests (`k8s/staging/`, ADR-011/014) | Railway `ARIMA Ops / production` (Python runtime) |
| Keys | local generated `.devcontainer/.env` | test / prod-like secrets | live environment secrets |
| URL | `http://localhost:8080/app/` | cluster ingress, not approved for deploy | Railway production URL |
| Runtime | Rust API + nginx + Postgres (+ optional worker/redis) | Rust Core + worker + PostgreSQL + frontend (target) | root `Dockerfile` Python compatibility runtime |

See `production_runbook.md` for the operational checklist.

## 11. Configuration (env vars)

Key variables (full catalog in `docs/software/operations/environment-variables.md`; local names in `.env.example`).
Values below are **names/classes only** — never commit secret values. `local` values are generated by
`scripts/dev-env-setup.sh` into ignored `.devcontainer/.env`; `staging` and `production` values come from
the hosting platform's encrypted runtime-secret facility.

| Variable | Local (dev/test keys) | Staging (prod-like keys) | Production (live keys) | Secret? |
|---|---|---|---|---|
| `RUST_DATABASE_URL` / `DATABASE_URL` | `postgres://arima_runtime:<generated>@db:5432/arima_dev` (Rust) / `postgresql+asyncpg://...` (Python parity) | runtime Postgres URL (dedicated non-owner `NOBYPASSRLS` role) | live Postgres URL for approved production runtime (currently Python parity) | Yes |
| `MIGRATION_DATABASE_URL` | `postgresql+psycopg://arima_migrator:<generated>@db:5432/arima_dev` | migrator URL, migration job only — never in API/worker pods | operator/runbook step only — never in API runtime | Yes |
| `ARIMA_OUTBOX_DATABASE_URL` | `postgres://arima_outbox_worker:<generated>@db:5432/arima_dev` | worker-only URL (dedicated `arima_outbox_worker` role) | worker-only URL | Yes |
| `ARIMA_DB_RUNTIME_USER` | exported for local migrations | exported for migration jobs (migrations 0020/0027/0029/others fail closed without it) | exported for migration jobs | No |
| `ARIMA_DB_ADMIN_URL`, `ARIMA_DB_ADMIN_USER/PASSWORD` | local setup/tests only | not used by CI/deploy | not used by CI/deploy | Yes (local only) |
| `ARIMA_DB_AI_URL` / `ARIMA_DB_AI_USER/PASSWORD` | generated local read-only pool | optional dedicated read-only pool secret | optional; unset falls back to main pool | Yes |
| `ARIMA_OIDC_ISSUER` | `https://identity.example.invalid/auth/v1` (non-working placeholder) | staging IdP issuer URL | production IdP issuer URL (must match token `iss`) | No |
| `ARIMA_OIDC_JWKS_URL` | placeholder JWKS URL | staging IdP JWKS URL (HTTPS) | production IdP JWKS URL (HTTPS) | No |
| `ARIMA_OIDC_AUDIENCE` | `arima-api` | staging API audience | production API audience | No |
| `ARIMA_OIDC_TENANT_CLAIM` | `tenant_id` | signed tenant UUID claim path | signed tenant UUID claim path | No |
| `ARIMA_OIDC_CLIENT_ID` | empty (disables browser PKCE sign-in) | public client id for `{staging origin}/app/` | public client id for `{prod origin}/app/` | No (public) |
| `ARIMA_OUTBOX_WEBHOOK_URL` | unset / non-routable placeholder; loopback HTTP allowed only locally | staging HTTPS webhook receiver | production HTTPS webhook receiver | No (URL) |
| `ARIMA_OUTBOX_WEBHOOK_SECRET` | not put in `.devcontainer/.env` | ≥32-char shared HS-JWT secret | ≥32-char shared HS-JWT secret | Yes |
| `ARIMA_LLM_PROVIDER`, `ARIMA_LLM_BASE_URL`, `ARIMA_LLM_MODEL`, `ARIMA_LLM_TIMEOUT_SECS` | `ollama` / host Ollama URL / `gemma2:2b` / `30` | staged provider (remote must be HTTPS) | approved provider (remote must be HTTPS) | No |
| `ARIMA_LLM_API_KEY` | optional, ignored local env | provider key in secret store | provider key in secret store | Yes |
| `PORT` | `8000` (container) | platform/cluster port | injected by Railway `$PORT` — never hardcode | No |
| `RUST_LOG`, `ARIMA_LOG_FORMAT` | `info` (JSON logging default) | approved operational level | approved operational level | No |
| `ARIMA_API_UPSTREAM` | `http://10.0.0.1:8000` (or Compose API service origin) | private Rust Core API origin for frontend nginx | private Rust Core API origin for frontend nginx | No |
| `ARIMA_IDEMPOTENCY_RETENTION_DAYS` | default `30` | operator pruning job setting | operator pruning job setting | No |

Environment plan: **local** = disposable Compose stack with generated local credentials and
test keys, used for dev and CI smoke; **staging** = prod-like Kubernetes target (ADR-011/014),
digest-pinned images, prod-like secrets, manual deploy gated on owner inputs; **production** =
Railway production environment, currently the Python compatibility runtime pending roadmap
cutover gates. Build once, promote the same immutable artifact from local → staging → production;
keep the previous deployment as the rollback point. Secret values live in deployment secret stores
and are never committed.

## 12. Status & roadmap
See `ROADMAP.md`. Live delivery status, blockers and acceptance evidence are owned by
`docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`.

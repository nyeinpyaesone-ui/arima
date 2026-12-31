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
Key variables (full catalog in `docs/software/operations/environment-variables.md`; local names in `.env.example`):
- Database: `DATABASE_URL` / `RUST_DATABASE_URL` (runtime, secret), `MIGRATION_DATABASE_URL` (migrator only, secret), `ARIMA_OUTBOX_DATABASE_URL` (worker, secret), `ARIMA_DB_AI_URL` (optional read-only AI pool, secret), admin bootstrap vars for local setup.
- Identity: `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, `ARIMA_OIDC_JWKS_URL`, `ARIMA_OIDC_TENANT_CLAIM`, `ARIMA_OIDC_CLIENT_ID` (public client id).
- Outbox delivery: webhook destination and HS-JWT signing settings (secrets); AI provider `ARIMA_LLM_*` (API key secret).
- Runtime: `PORT`, `RUST_LOG`, `ARIMA_LOG_FORMAT`, frontend container `ARIMA_API_UPSTREAM` and listen port. Secret values live in deployment secret stores and are never committed.

## 12. Status & roadmap
See `ROADMAP.md`. Live delivery status, blockers and acceptance evidence are owned by
`docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`.

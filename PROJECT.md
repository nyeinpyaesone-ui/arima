# arima — Project Reference

> **arima** is a modular-monolith ERP operations platform unifying finance, procurement, inventory, and treasury with audit-grade tenant isolation and database-enforced AI tool boundaries.
> **Live:** N/A (pre-staging) · **Version:** 0.1.0 · **Owner:** nyeinpyaesone-ui

## 1. What it is & positioning
- **Problem it solves:** Mid-market companies need PostgreSQL-grade data integrity for multi-entity operations without SAP/Oracle cost.
- **ICP (who it's for):** 50-500 employee companies running complex multi-entity operations requiring financial/inventory/treasury control.
- **Category:** Open-source ERP / Operations platform / Financial management system
- **Differentiators:**
  - Transaction-local tenant context via `SET LOCAL` — zero cross-tenant leakage with pooled connections
  - Outbox pattern with bounded dead-letter replay — at-least-once delivery, operator-controlled
  - AI tool boundary enforced at database layer (least-privilege role, column-limited grants, forced RLS)
  - NUMERIC end-to-end for money/quantities — no float in ledger or stock
- **Honest limits:** Not a drop-in replacement for SAP S/4HANA or Oracle NetSuite. Requires Rust/Python ops capability. AI tools read-only (supplier search only). Staging-only k8s path; no production k8s in repo.

## 2. Tech stack
| Layer | Choice |
|---|---|
| App / server | Rust (Axum 0.8, Tokio 1, SQLx 0.9 Postgres-only) + Python/FastAPI parity |
| Language / runtime | Rust 1.100.1 (edition 2024), Python 3.12 |
| Storage | PostgreSQL 17 (Alembic migrations, forced RLS, NUMERIC for money) |
| Frontend | Vanilla HTML/CSS/JS embedded via `include_str!` served at `/app/` |
| Proxy / host (prod) | Nginx + systemd (staging: k8s staging namespace, no prod k8s in repo) |
| Auth / billing | OIDC (external provider), short-lived access tokens, no built-in billing |

## 3. Repository layout
```
arima/
├── rust-api/                 # Canonical Rust API (arima-api bin + outbox-worker bin)
│   ├── src/
│   │   ├── main.rs           # Composition root, routes, middleware
│   │   ├── bin/outbox-worker.rs
│   │   ├── finance_reports.rs
│   │   ├── ai_tools.rs
│   │   ├── domain.rs
│   │   └── ...
│   └── Cargo.toml
├── app/                      # Python/FastAPI parity runtime
├── web/                      # Embedded static assets (HTML/CSS/JS)
├── migrations/versions/      # Alembic migration lineage (single source)
├── scripts/
│   ├── db/                   # grant/verify/rls-audit SQL
│   └── qualification/        # Disposable DB test scripts
├── supabase/                 # Separate auth/RLS lineage (not Alembic)
├── k8s/staging/              # Staging k8s manifests (manual dispatch only)
├── integrations/php-client/  # Independent PHP 8.5 Composer package
├── .ship/                    # Ship pipeline state, context packs, handoffs
├── audits/                   # QA audit files
└── deliverables/             # Phase handoff artifacts
```

## 4. Core engine / logic
- **Tenant isolation:** Every request runs in a transaction with `SET LOCAL app.tenant_id = <uuid>`. All tenant-owned tables have forced RLS policies on `tenant_id`.
- **Financial writes:** Single transaction — permission check → tenant context → write → audit record → idempotency key.
- **Outbox delivery:** Events written to `integration_outbox` in same transaction. Separate worker process delivers with exponential backoff, bounded retries, dead-letter queue, and operator replay.
- **AI boundary:** Single allowlisted read tool `procurement.search_suppliers` via `arima_ai_read` role with column-limited SELECT on `suppliers` table. No mutating tools.

## 5. Lifecycle / main flow
1. Request arrives → OIDC token validated → permissions extracted
2. Handler opens transaction → `SET LOCAL app.tenant_id` → `authorize_in_transaction()`
3. Domain logic executes → writes to tenant-scoped tables
4. Audit event appended → idempotency key recorded (if mutation)
5. Outbox event inserted (if external delivery needed)
6. Transaction commits → response returned

## 6. Data model
| Table/Collection | Purpose |
|---|---|
| `tenants` | Top-level isolation boundary |
| `users` | Authenticated actors per tenant |
| `accounts` | Chart of accounts |
| `journal_entries` + `journal_lines` | Immutable posted financial records |
| `sales_invoices` + `customer_receipts` | AR lifecycle |
| `supplier_invoices` + `supplier_payments` | AP lifecycle |
| `suppliers` | Procurement suppliers (AI-readable columns) |
| `inventory_items` + `stock_movements` + `stock_balances` | Inventory |
| `integration_outbox` | External event delivery queue |
| `idempotency_keys` | Deduplication for retries |
| `audit_events` | Immutable audit trail with hash chaining |
| `permissions` | Global permission catalog |

All access parameterized; reads/writes owner-scoped.

## 7. Routes & API
- **Public / indexable:** `/health/live`, `/health/ready`, `/health/startup`, `/metrics` (internal only)
- **App / noindex:** `/app/*` (embedded SPA)
- **Authed (under `/api/v1`):** Finance reports, AR/AP, inventory, procurement, treasury, accounting
- **Admin:** User/tenant management, permission grants, migration status
- **Webhooks:** Outbox delivery callbacks (HMAC verified)
- **MCP:** `POST /api/v1/mcp` (read-only tool execution)

## 8. Auth, plans, quotas, billing
- **Auth method:** OIDC (external provider), short-lived access tokens
- **Plans/limits:** Not implemented — no built-in billing
- **Billing + webhook events:** N/A

## 9. Security posture
- **Authn/z:** OIDC token validation, permission-based authorization per route, tenant-scoped RLS
- **Injection defense:** SQLx parameterized queries only; dynamic SQL uses audited `AssertSqlSafe`
- **SSRF:** No outbound HTTP from request handlers (outbox worker handles delivery)
- **Secret handling:** `.env` gitignored; hosted PG uses `sslmode=verify-full` + CA cert; no service-role keys
- **Headers:** Security headers via Nginx; CSP for `/app/`

## 10. Deployment & operations
| | Local (dev) | Staging | Production |
|---|---|---|---|
| Host | Docker Compose (`.devcontainer/compose.yaml`) | k8s `arima-staging` namespace | VM + systemd (no k8s in repo) |
| Keys | Test keys in `.devcontainer/.env` | Test/prod-like in GH Environments | Live keys in GH Environments |
| URL | `http://127.0.0.1:8080` | Manual dispatch via `k8s/staging/` | N/A (ADR-011) |

See `production_runbook.md` for the full ops checklist.

## 11. Configuration (env vars)
Key vars (mirror in `.env.example`):
- `RUST_DATABASE_URL` / `DATABASE_URL` — required at startup
- `ARIMA_DB_ADMIN_URL` — bootstrap/admin operations
- `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_URL`, `ARIMA_OUTBOX_WEBHOOK_SECRET` — outbox worker
- `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE` — OIDC config
- `ARIMA_LOG_FORMAT` — `json` (default) or `text`
- Hosted PG: `sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt`

## 12. Status & roadmap
See `ROADMAP.md`.
# ARIMA Operations Platform

Independent implementation for the ARIMA Enterprise Operations Platform.

## Current status

This repository is an API and data-security foundation, not a feature-complete ERP release. Business modules, authentication, authorization, financial workflows, and recovery procedures must be implemented and qualified before production use.

## Architecture guardrails

- Modular monolith first; avoid premature service decomposition.
- Python 3.12.13, FastAPI 0.115.0, async SQLAlchemy 2.x, and PostgreSQL.
- PostgreSQL is the authoritative store for business and financial state.
- Redis, if introduced, is for cache/coordination—not financial truth.
- Financial writes must be transactional, idempotent, tenant-scoped, and auditable.
- AI integrations must not bypass business policy or authoritative commits.
- No production credentials or secrets belong in Git.

## Local development

```bash
python3.12 -m venv .venv
. .venv/bin/activate
pip install -r requirements-dev.txt
uvicorn app.main:app --reload
pytest
```

API docs are available at `/docs` when the service is running.

## Health endpoints

- `GET /health/live` — process liveness.
- `GET /health/ready` — process readiness; checks PostgreSQL when `DATABASE_URL` is configured.
- `GET /` — service metadata.

## Database role separation

- `DATABASE_URL` is the API runtime connection. It must use a dedicated non-superuser role with `NOBYPASSRLS`, and that role must not own the protected tables.
- `MIGRATION_DATABASE_URL` is the separate Alembic migration-owner connection. Supply it only to the migration job; do not expose the owner connection to the API service.
- For local development, Alembic falls back to `DATABASE_URL` when `MIGRATION_DATABASE_URL` is absent. CI uses one isolated ephemeral database role for both paths only.

## Inventory controls

The initial inventory slice supports tenant-scoped warehouses and SKUs, base-unit quantities, receipt/issue movements, reservations, release/consumption, and stock balance queries. PostgreSQL triggers maintain on-hand/reserved balances; stock movements are append-only and reservations allow only `ACTIVE → RELEASED | CONSUMED` transitions. Available stock cannot become negative or fall below reserved stock.

Receipt unit cost is retained as source data only. No inventory costing/valuation method, unit conversion, warehouse transfer, lot/serial tracking, branch dimension, purchase-order receiving workflow, or demand forecast is implemented yet. Do not treat stored receipt cost as a valuation report. The API runtime role should have SELECT-only access to `stock_balances`; balance writes are trigger-owned.

## Authentication

Protected API requests use an external OIDC provider. Configure:

- `ARIMA_OIDC_ISSUER` — exact HTTPS issuer identifier.
- `ARIMA_OIDC_AUDIENCE` — API audience expected in access tokens.
- `ARIMA_OIDC_TENANT_CLAIM` — signed UUID tenant claim name; defaults to `tenant_id`.

The API validates issuer discovery, JWKS signatures, audience, expiry, issued-at, subject, and the configured tenant claim. Signing-key rotation is refreshed automatically. Each verified issuer/subject must have a provisioned row in `user_identities` mapped to an active tenant user. Role permissions are resolved from tenant-scoped assignments.

There is no local registration, password-login, or refresh-token endpoint. The selected OIDC provider owns interactive login and refresh-token lifecycle. Until provider configuration and tenant-claim mapping are supplied, protected endpoints fail closed with HTTP 503.

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources remain excluded from the live service until their data model, migration strategy, runtime role separation, and recovery requirements are reviewed.

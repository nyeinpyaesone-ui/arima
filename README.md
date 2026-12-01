# ARIMA Operations Platform

Independent implementation for the ARIMA Enterprise Operations Platform.

## Current status

This repository starts with a deployable API foundation, not a feature-complete ERP release. The first increment establishes the application entry point, container build, health endpoints, and deployment definition. Business modules, persistence, authentication, authorization, audit trails, and integration workflows must be implemented and qualified before production use.

## Architecture guardrails

- Modular monolith first; avoid premature service decomposition.
- PostgreSQL is the authoritative store for business and financial state.
- Redis, if introduced, is for cache/coordination—not financial truth.
- Financial writes must become transactional, idempotent, tenant-scoped, and auditable.
- AI integrations must not bypass business policy or authoritative commits.
- No production credentials or secrets belong in Git.

## Local development

```bash
python -m venv .venv
. .venv/bin/activate
pip install -r requirements-dev.txt
uvicorn app.main:app --reload
pytest
```

API docs are available at `/docs` when the service is running.

## Supabase Auth

The FastAPI backend verifies Supabase Auth bearer access tokens using the ARIMA project's JWKS endpoint. Copy `.env.example` to `.env` and configure the project URL and publishable key. Keep `SUPABASE_SECRET_KEY` in the deployment secret manager only; it is not required for JWT verification and must never be exposed to a client.

- `GET /api/v1/auth/me` — protected endpoint returning the verified user's ID, email, and role.
- Tokens must have a valid signature, the ARIMA project issuer, audience `authenticated`, and required expiry/subject claims.
- The API fails closed when the token is invalid or Supabase auth is not configured.

The API currently uses Python/FastAPI. The JavaScript package `@supabase/server` is not a Python dependency; this implementation uses PyJWT with Supabase JWKS verification.

## Health endpoints

- `GET /health/live` — process liveness.
- `GET /health/ready` — readiness of the current dependency-free baseline.
- `GET /` — service metadata.

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources are intentionally excluded until their data model, migration strategy, and runtime requirements are implemented and reviewed.

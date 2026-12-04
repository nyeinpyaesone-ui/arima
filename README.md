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

Clients authenticate with Supabase Auth and send the returned access token as `Authorization: Bearer <access-token>`. Use `.env.example` as a template for runtime environment variables. Set `SUPABASE_URL` to the ARIMA Supabase project URL for both routes.

- `GET /api/v1/me` validates the token with the project's Auth user endpoint and returns the verified user's ID and email. Set `SUPABASE_PUBLISHABLE_KEY` to the project's publishable key. Missing or invalid tokens receive `401`; missing configuration or an Auth service outage receives `503`.
- `GET /api/v1/auth/me` verifies the token with PyJWT using the project's JWKS and returns the user's ID, email, and role. `SUPABASE_JWKS_URL` is optional and defaults to the project's Auth JWKS endpoint. Tokens must have a valid signature, the project issuer, audience `authenticated`, and required expiry and subject claims. Missing or invalid tokens and JWKS failures receive `401`; missing project configuration receives `503`.

Neither route requires a Supabase secret or service role key. Keep such keys in the deployment secret manager and never expose them to clients.

This repository is currently an API-only FastAPI service; it does not contain a browser frontend or login page. Authorization roles, tenant membership, and business-data access policies are not inferred from user-editable metadata and must be added explicitly when those application domains are introduced.

## Health endpoints

- `GET /health/live` — process liveness.
- `GET /health/ready` — readiness of the current dependency-free baseline.
- `GET /` — service metadata.

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources are intentionally excluded until their data model, migration strategy, and runtime requirements are implemented and reviewed.

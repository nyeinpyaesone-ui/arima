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

The API validates Supabase access tokens with the project's Auth user endpoint. Configure these environment variables in the runtime (and locally in an untracked `.env` file):

- `SUPABASE_URL=https://cbfuumwdwcnkyrlvryvt.supabase.co`
- `SUPABASE_PUBLISHABLE_KEY` — the project's publishable API key. This is safe to use as an API key, but keep runtime configuration outside Git.

Never configure a Supabase secret/service-role key in the application or expose one to clients.

Clients authenticate with Supabase Auth and send the returned access token as `Authorization: Bearer <access-token>`. The protected `GET /api/v1/me` route verifies the token with Supabase and returns the verified user's ID and email. Missing or invalid tokens receive `401`; missing runtime configuration or an Auth service outage receives `503`.

This repository is currently an API-only FastAPI service; it does not contain a browser frontend or login page. Authorization roles, tenant membership, and business-data access policies are not inferred from user-editable metadata and must be added explicitly when those application domains are introduced.

## Health endpoints

- `GET /health/live` — process liveness.
- `GET /health/ready` — readiness of the current dependency-free baseline.
- `GET /` — service metadata.

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources are intentionally excluded until their data model, migration strategy, and runtime requirements are implemented and reviewed.

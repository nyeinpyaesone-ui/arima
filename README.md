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

## Health endpoints

- `GET /health/live` — process liveness.
- `GET /health/ready` — readiness of the current dependency-free baseline.
- `GET /` — service metadata.

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources are intentionally excluded until their data model, migration strategy, and runtime requirements are implemented and reviewed.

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

## Deployment

Render Blueprint configuration is maintained in `render.yaml`. The initial deployment is an API-only baseline in Singapore. Database and worker resources remain excluded from the live service until their data model, migration strategy, runtime role separation, and recovery requirements are reviewed.

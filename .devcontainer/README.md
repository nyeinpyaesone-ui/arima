# ARIMA Dev Container

## Requirements

- Visual Studio Code or GitHub Codespaces with the Dev Containers support.
- Docker Engine with the Compose v2 plugin (or the managed Codespaces container runtime).

## Start

1. Open the repository in VS Code and choose **Dev Containers: Reopen in Container**, or create a Codespace from this branch/PR.
2. Wait for the Python development dependencies to install.
3. Apply the local PostgreSQL schema: `alembic upgrade head`.
4. Start the API: `uvicorn app.main:app --host 0.0.0.0 --port 8000 --reload`.
5. Run checks: `ruff check app migrations tests && pytest`.

The API is forwarded on port 8000 and the development PostgreSQL service on port 5432. The database is PostgreSQL 18, matching CI. The compose environment supplies separate runtime (`DATABASE_URL`, asyncpg) and migration (`MIGRATION_DATABASE_URL`, psycopg) URLs.

## Local-only data and credentials

The PostgreSQL credentials in `.devcontainer/compose.yaml` are disposable local-development defaults only. They are not production credentials and must never be copied into Render, GitHub secrets, or a deployed environment. The database is persisted in the named `arima-postgres-data` volume. To destroy local development data intentionally, run `docker compose --file .devcontainer/compose.yaml down --volumes`.

## Scope

This container supports the current Python 3.12 / FastAPI / SQLAlchemy application and its PostgreSQL-backed migrations and tests. Redis, workers, frontend services, and external identity-provider emulators are intentionally omitted until the repository implements and needs them. No Render service, remote database, migration, or deployment is changed by using this container.

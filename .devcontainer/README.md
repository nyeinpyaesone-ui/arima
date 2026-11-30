# ARIMA Dev Container

## Requirements

- Visual Studio Code or GitHub Codespaces with the Dev Containers support.
- Docker Engine with the Compose v2 plugin (or the managed Codespaces container runtime).

## Start

1. Open the repository in VS Code and choose **Dev Containers: Reopen in Container**, or create a Codespace from this branch/PR.
2. Wait for the `updateContentCommand` to install the Python development dependencies from `requirements-dev.txt`.
3. Apply the local PostgreSQL schema: `alembic upgrade head`.
4. Start the API: `uvicorn app.main:app --host 0.0.0.0 --port 8000 --reload`.
5. Check readiness at `http://localhost:8000/health/ready`.
6. Run checks: `ruff check app migrations tests && pytest`.

The API is forwarded on port 8000 and the development PostgreSQL service on port 5432. The database is PostgreSQL 18, matching CI. The Compose environment supplies separate runtime (`DATABASE_URL`, asyncpg) and migration (`MIGRATION_DATABASE_URL`, psycopg) URLs. The API container runs as the non-root `vscode` user; the Python user-script directory is included in `PATH` so commands such as `alembic` resolve consistently in CI and the Dev Container.

## Codespaces prebuilds

Prebuilds are configured in GitHub repository settings; they are not enabled by adding a workflow file.

1. Open **Repository Settings → Codespaces → Prebuilds**.
2. Create a prebuild configuration for the intended branch and `.devcontainer/devcontainer.json`.
3. Choose the Codespaces region closest to the development team and configure the desired update trigger.
4. If the repository UI offers pull-request prebuilds for the selected base branch, enable that option only after reviewing its build-minute/storage impact.
5. Wait for the prebuild to complete, then create a fresh Codespace from the target branch or pull request and confirm it is marked as prebuilt.
6. In the new Codespace, verify `alembic upgrade head`, `pytest`, API startup, and `/health/ready`.

Do not treat a successful Docker Compose CI smoke test or image build as proof that an interactive Codespace launch or prebuild has succeeded. Recheck prebuild status after changing the Dev Container definition or dependency files.

## Local-only data and credentials

The PostgreSQL credentials in `.devcontainer/compose.yaml` are disposable local-development defaults only. They are not production credentials and must never be copied into Render, GitHub secrets, or a deployed environment. The database is persisted in the named `arima-postgres-data` volume. To destroy local development data intentionally, run `docker compose --file .devcontainer/compose.yaml down --volumes`.

## Scope

This container supports the current Python 3.12 / FastAPI / SQLAlchemy application and its PostgreSQL-backed migrations and tests. Redis, workers, frontend services, and external identity-provider emulators are intentionally omitted until the repository implements and needs them. No Render service, remote database, migration, or deployment is changed by using this container.

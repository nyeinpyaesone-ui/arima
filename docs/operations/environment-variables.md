# ARIMA environment and secret contract

This file is the repository's configuration inventory. Keep secret values out of Git, workflow YAML, logs, build arguments, frontend bundles, and Notion.

## Local development

Run `./scripts/dev-env-setup.sh`. It creates an ignored root `.env` with independently generated random local-only passwords. The checked-in `.env.example` documents the names and URL formats; its placeholder values are not credentials.

| Variable | Consumer | Purpose / source |
|---|---|---|
| `ARIMA_DB_NAME` | local Compose | Local database name; default `arima_dev`. |
| `ARIMA_DB_ADMIN_USER`, `ARIMA_DB_ADMIN_PASSWORD` | local Compose/bootstrap only | Disposable local bootstrap administrator. Never place this identity in an API service. |
| `ARIMA_DB_RUNTIME_USER`, `ARIMA_DB_RUNTIME_PASSWORD` | local Compose/bootstrap | Dedicated non-owner `NOBYPASSRLS` application role. |
| `ARIMA_DB_MIGRATOR_USER`, `ARIMA_DB_MIGRATOR_PASSWORD` | local Compose/bootstrap | Separate migration-owner role. Do not expose it to the API process. |
| `ARIMA_DB_ADMIN_URL` | local bootstrap/tests | Admin connection; used only by the local setup script and test fixtures. |
| `DATABASE_URL` | legacy Python parity runtime | Async PostgreSQL URL using `arima_runtime`; never the migration URL. |
| `RUST_DATABASE_URL` | Rust API | PostgreSQL URL using `arima_runtime`; primary Rust connection setting. |
| `MIGRATION_DATABASE_URL` | Alembic | Synchronous PostgreSQL URL using `arima_migrator`; schema changes only. |
| `ARIMA_OIDC_ISSUER` | Rust/Python auth | Exact HTTPS issuer URL from the chosen development/production OIDC provider. Public configuration, not a signing secret. |
| `ARIMA_OIDC_AUDIENCE` | Rust/Python auth | API audience configured in that OIDC provider. |
| `ARIMA_OIDC_TENANT_CLAIM` | Rust/Python auth | Tenant UUID claim name; default `tenant_id`. Must match the provider's signed access-token contract. |
| `PORT` | Rust API / Render | HTTP listen port. Local Dev Container sets 8000; Render injects its service port. |
| `RUST_LOG` | Rust API | Tracing filter; local default `info`. |

The API process receives only the runtime database URL in deployed environments. The migration-owner URL belongs in a protected migration execution context, not in the web service. The local Dev Container is a developer workspace and intentionally has local-only bootstrap credentials to provision its disposable database.

## GitHub Actions

The current workflows use the automatically issued `GITHUB_TOKEN`. The GHCR publishing job alone receives `packages: write`; PR validation and test jobs remain read-only. No manually copied PAT, Render token, database password, OIDC private key, or custom repository secret is required for the existing workflows.

Do not add a PAT just to publish the Dev Container image. Keep package publishing limited to the trusted push/workflow-dispatch job and retain immutable `sha-<commit>` tags.

## Render production configuration — not applied

The currently inspected service `arima-platform-api-5tmh` still tracks `main`, uses the Python Dockerfile, and auto-deploys on commits. The service has not been migrated to Rust and no live environment values were read or changed as part of this repository work.

Only after Rust API parity and the release gates pass should the production web service receive:

| Variable | Required value source | Handling |
|---|---|---|
| `RUST_DATABASE_URL` | Render Postgres internal connection string for the approved production database, using a dedicated non-owner `NOBYPASSRLS` role | Secret; provision from the actual database, never fabricate or commit. |
| `ARIMA_OIDC_ISSUER` | Exact issuer URL from the selected production identity provider | Public configuration; must exactly match JWT `iss`. |
| `ARIMA_OIDC_AUDIENCE` | API audience registered with that provider | Public configuration; must match JWT `aud`. |
| `ARIMA_OIDC_TENANT_CLAIM` | Provider's signed tenant UUID claim | Non-secret configuration; default `tenant_id` only if verified with real tokens. |
| `RUST_LOG` | Approved operational logging level | Non-secret; `info` is the conservative default. |
| `PORT` | Render platform | Do not hardcode or manually set merely to match a local port; the server binds `0.0.0.0:$PORT`. |

Do not add production database resources, roles, secrets, environment groups, or OIDC values until the actual provider/database are selected and the migration/cutover is approved. The Render Blueprint is intentionally left on the current Python Docker runtime in this PR. No live Render mutation or deployment is part of this change.

## Frontend configuration contract

There is no frontend source tree in the current repository. When a frontend is added, expose only a public API origin/prefix such as `VITE_API_BASE_URL=https://<approved-api-host>/api/v1`. Never place database URLs, OIDC client secrets, private signing keys, Render/GitHub tokens, or service credentials in `VITE_*` variables. Obtain user access tokens through the selected OIDC client flow and send them as `Authorization: Bearer <access-token>`.

Until an actual frontend origin and hosting topology exist, do not add wildcard CORS. Prefer a same-origin reverse proxy; otherwise configure a strict allow-list for the confirmed frontend origin.

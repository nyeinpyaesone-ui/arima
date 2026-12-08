# ARIMA environment and secret contract

This file is the repository's configuration inventory. Keep secret values out of Git, workflow YAML, logs, build arguments, frontend bundles, and Notion.

## Local development

Run ./scripts/dev-env-setup.sh. It creates the ignored `.devcontainer/.env` with independently generated random local-only passwords. If the legacy root `.env` exists, the setup script migrates it without changing credentials. If a persisted ARIMA database volume exists but neither credential file is available, setup fails closed rather than generating a password that cannot authenticate to the existing database. `ARIMA_DB_HOST_PORT` defaults to 5432 and controls only the host-published port; container-to-container URLs always use `db:5432`. Passwords must use URI-unreserved characters because they are embedded in local connection URLs. The checked-in .env.example documents the names and URL formats; its placeholder values are not credentials.

| Variable | Consumer | Purpose / source |
|---|---|---|
| ARIMA_DB_NAME | local Compose | Local database name; default arima_dev. |
| ARIMA_DB_ADMIN_USER, ARIMA_DB_ADMIN_PASSWORD | local Compose/bootstrap only | Disposable local bootstrap administrator. Never place this identity in an API service. |
| ARIMA_DB_RUNTIME_USER, ARIMA_DB_RUNTIME_PASSWORD | local Compose/bootstrap | Dedicated non-owner NOBYPASSRLS application role. |
| ARIMA_DB_MIGRATOR_USER, ARIMA_DB_MIGRATOR_PASSWORD | local Compose/bootstrap | Separate migration-owner role. Do not expose it to the API process. |
| ARIMA_DB_ADMIN_URL | local bootstrap/tests | Admin connection; used only by the local setup script and test fixtures. |
| DATABASE_URL | legacy Python parity runtime | Async PostgreSQL URL using arima_runtime; never the migration URL. |
| RUST_DATABASE_URL | Rust API | PostgreSQL URL using arima_runtime; primary Rust connection setting. |
| MIGRATION_DATABASE_URL | Alembic | Synchronous PostgreSQL URL using arima_migrator; schema changes only. |
| SUPABASE_URL | Rust API | Public Supabase project URL. Used to derive the issuer when ARIMA_OIDC_ISSUER is omitted. |
| SUPABASE_JWKS_URL | Rust API | Public HTTPS JWKS endpoint used to verify asymmetric access-token signatures. |
| ARIMA_OIDC_ISSUER | Rust/Python auth | Exact HTTPS issuer URL from the chosen OIDC provider. For Supabase this is SUPABASE_URL/auth/v1. |
| ARIMA_OIDC_AUDIENCE | Rust/Python auth | Expected JWT audience. Supabase authenticated-user tokens use authenticated. |
| ARIMA_OIDC_TENANT_CLAIM | Rust/Python auth | Signed tenant UUID claim path. Both runtimes support dotted paths. For the ARIMA Supabase hook use the top-level tenant_id claim emitted after validating app_metadata.active_tenant_id against an active membership. Never source authorization claims from user_metadata. |
| PORT | Rust API / Render | HTTP listen port. Local Dev Container sets 8000; Render injects its service port. |
| RUST_LOG | Rust API | Tracing filter; local default info. |

The Rust API and legacy Python parity runtime verify OIDC access tokens using asymmetric signing keys from the configured JWKS endpoint. Both require exact issuer and audience validation, reject unsupported signing algorithms, and resolve the configured tenant claim before performing the existing issuer/subject identity lookup, active-user/tenant checks, permission resolution, and transaction-scoped tenant context.

For the ARIMA Supabase integration, the custom access-token hook reads the trusted admin-controlled app_metadata.active_tenant_id value, verifies that it matches an active row in public.arima_tenant_memberships, and emits the validated UUID as a top-level tenant_id claim. Set ARIMA_OIDC_TENANT_CLAIM=tenant_id. Never configure app_metadata.active_tenant_id as the API's tenant claim: it is the hook's trusted input, not its output. Never use user_metadata or a client-supplied tenant value. The emitted tenant UUID must correspond to an existing ARIMA tenant and issuer/subject identity mapping; otherwise the API correctly rejects the request.

The verified ARIMA Supabase project for this integration is `arima` (`gjvzghqblfkvdcedyulv`), region `ap-southeast-1`, currently `ACTIVE_HEALTHY` with PostgreSQL 17.12. The public Auth issuer is `https://gjvzghqblfkvdcedyulv.supabase.co/auth/v1`; the JWKS endpoint is `https://gjvzghqblfkvdcedyulv.supabase.co/auth/v1/.well-known/jwks.json`. The older reference `cbfuumwdwcnkyrlvryvt` is stale and must not be used for this ARIMA integration. Before any future production migration or Auth Hook activation, independently verify that the target deployment environment is intentionally bound to this project; repository configuration alone is not deployment authorization.

The Rust service does not call Supabase's Data API, so SUPABASE_PUBLISHABLE_KEY and SUPABASE_SECRET_KEY are not required. Never add a secret key to Git, frontend variables, image build arguments, or logs. Supabase secret keys bypass RLS and must remain server-only if another trusted service later needs them.

The @supabase/server package is a JavaScript server/Edge runtime library, not a Rust crate. ARIMA's canonical API is Rust/Axum, so do not add npm dependencies or an npm lockfile for this integration. The optional supabase/server AI skill is also unnecessary until a JavaScript Edge Function or API is introduced.

## GitHub Actions

The tracked `.github/workflows/arima-core-qualification.yml` runs on pushes to `arima` and the qualification branch, pull requests targeting `arima`, and manual dispatch. It has two distinct PostgreSQL qualification paths:

1. A disposable Dev Container Compose smoke test creates local-only credentials, validates the Compose model, builds and starts the `app` and PostgreSQL services, runs the in-container bootstrap, and verifies the runtime and migration database roles can connect.
2. A separate ephemeral GitHub Actions PostgreSQL service runs the Alembic upgrade/downgrade/upgrade lineage, least-privilege grants, outbox worker ACL/recovery tests, Rust formatting/Clippy/tests, non-root API and worker image builds, API readiness/fail-closed auth, Python parity tests and backup/restore smoke.

The tenant-hook and RLS ACL workflows use separate disposable PostgreSQL fixtures. Their success proves only the checked-in SQL/ACL behavior against those fixtures; it does not prove a remote Supabase migration, live project ACL remediation or real Supabase Auth hook activation. A skipped Preview check is not a deployment.

Check every result against the current PR head SHA. A push run and a pull-request run are separate events; queued, skipped, startup-failed, stale-head or incomplete runs are not passing qualification. Keep PR validation read-only with `contents: read`. Grant `packages: write` only to a separate trusted image-publishing job after release policy is approved. Core CI must not depend on production database URLs, Supabase service-role keys, Render/Vercel tokens or personal access tokens. The PostgreSQL service is ephemeral and discarded with the hosted runner after the job.

## Credential and environment placement

Use `supabase/.env.local` for local Supabase CLI credentials. Generate it
with `bash scripts/supabase-env-setup.sh`; the script prompts without echoing
and writes the file with mode `0600`. It is ignored by Git. Do not store real
values in `.env.example`.

| Variable | Type | Value / location |
|---|---|---|
| `SUPABASE_PROJECT_REF` | Public identifier | `gjvzghqblfkvdcedyulv`; explicit remote target |
| `SUPABASE_PROJECT_ID` | Public CLI selector | Same project ref; CLI v3 uses it to select a bare `--remote` target |
| `SUPABASE_ACCESS_TOKEN` | Secret | Local `supabase/.env.local`; GitHub Environment secret only for an approved deployment workflow |
| `SUPABASE_DB_PASSWORD` | Secret | Local `supabase/.env.local`; pass explicitly with `--password` for remote database commands |
| `SUPABASE_DB_HOST/PORT/NAME/USER/SSLMODE` | Connection metadata | Shared pooler endpoint; administration/inspection only |
| `RUST_DATABASE_URL` | Secret connection URL | Rust runtime secret store; dedicated non-owner `NOBYPASSRLS` application role |
| `MIGRATION_DATABASE_URL` | Secret connection URL | Alembic migration job only; separate migration role |

The shared-pooler user `postgres.gjvzghqblfkvdcedyulv` is an administrative
connection identity, not the ARIMA API runtime role. Do not copy it into
`RUST_DATABASE_URL` or replace the existing Alembic `MIGRATION_DATABASE_URL`
with it. Provision a dedicated runtime role and connection string before
connecting the Rust API to this Supabase database. Do not invent or commit
those credentials.

The Rust API verifies access tokens using the public issuer, audience and
JWKS endpoint. It does not require a Supabase publishable key or secret key.
Do not add Supabase secret keys, legacy `service_role` keys, database
passwords, or personal access tokens to browser variables, `VITE_*` values,
Docker build arguments, or repository files.

For GitHub Actions, keep qualification workflows secretless and read-only.
Create protected `staging` and `production` Environments only when their
deployment workflows are ready. Store `SUPABASE_ACCESS_TOKEN` and
`SUPABASE_DB_PASSWORD` as Environment secrets, require reviewers, and scope
them to a job that explicitly targets the matching project ref. Do not add
these credentials as repository-wide secrets or expose them to fork PRs.
No GitHub secrets or remote deployment workflow are created by this change.

For a reviewed Supabase migration, use CLI v3 with an explicit target:
`supabase migration list --remote="$SUPABASE_PROJECT_REF"`, then
`supabase db push --dry-run --remote="$SUPABASE_PROJECT_REF" --password "$SUPABASE_DB_PASSWORD"`.
Only after reviewing the preview and obtaining release approval may the
actual `db push` be run. CLI v3 database commands default to local unless
`--remote` is specified. Supabase-owned migrations remain under
`supabase/migrations/`; ARIMA business-schema migrations remain under the
existing Alembic `migrations/` lineage.


## Render production configuration — not applied

The currently inspected service arima-platform-api-5tmh still tracks main, uses the Python Dockerfile, and auto-deploys on commits. The service has not been migrated to Rust and no live environment values were read or changed as part of this repository work.

Only after Rust API parity and the release gates pass should the production web service receive:

| Variable | Required value source | Handling |
|---|---|---|
| RUST_DATABASE_URL | Render Postgres internal connection string for the approved production database, using a dedicated non-owner NOBYPASSRLS role | Secret; provision from the actual database, never fabricate or commit. |
| SUPABASE_URL | Approved Supabase Auth project URL | Public configuration; verify project ownership and issuer before enabling. |
| SUPABASE_JWKS_URL | Approved Supabase Auth JWKS endpoint | Public HTTPS URL; verify it belongs to the selected issuer. |
| ARIMA_OIDC_ISSUER | Exact issuer URL from the selected production identity provider | Public configuration; must exactly match JWT iss. |
| ARIMA_OIDC_AUDIENCE | API audience registered with that provider | Public configuration; must match JWT aud. |
| ARIMA_OIDC_TENANT_CLAIM | tenant_id for the ARIMA Supabase hook; otherwise the provider's signed tenant UUID claim | Non-secret configuration. The claim must be populated by trusted admin provisioning and match the existing ARIMA tenant/identity mapping. |
| RUST_LOG | Approved operational logging level | Non-secret; info is the conservative default. |
| PORT | Render platform | Do not hardcode or manually set merely to match a local port; the server binds 0.0.0.0:$PORT. |

Do not add production database resources, roles, secrets, environment groups, or OIDC values until the actual provider/database are selected and the migration/cutover is approved. The Render Blueprint is intentionally left on the current Python Docker runtime in this PR. No live Render mutation or deployment is part of this change.

## Frontend configuration contract

There is no frontend source tree in the current repository. When a frontend is added, expose only a public API origin/prefix such as VITE_API_BASE_URL=https://approved-api-host.example/api/v1. Never place database URLs, OIDC client secrets, private signing keys, Render/GitHub tokens, or service credentials in VITE_* variables. Obtain user access tokens through the selected OIDC client flow and send them as Authorization: Bearer <access-token>.

Until an actual frontend origin and hosting topology exist, do not add wildcard CORS. Prefer a same-origin reverse proxy; otherwise configure a strict allow-list for the confirmed frontend origin.

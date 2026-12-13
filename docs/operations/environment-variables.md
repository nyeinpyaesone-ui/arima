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
| ARIMA_LLM_PROVIDER | Rust AI agent | `ollama` or `openai-compatible`; local development defaults to host-managed Ollama. |
| ARIMA_LLM_BASE_URL | Rust AI agent | OpenAI-compatible base URL. Local Compose defaults to `http://host.docker.internal:11434/v1`; remote endpoints must use HTTPS. |
| ARIMA_LLM_MODEL | Rust AI agent | Explicit model identifier; local development default is `gemma2:2b`. |
| ARIMA_LLM_API_KEY | Rust AI agent | Optional provider bearer credential. Keep in ignored local env or the approved runtime secret store; never expose to browser or commit. |
| ARIMA_LLM_TIMEOUT_SECS | Rust AI agent | Provider request timeout; default 30 seconds, bounded to 1–60. |
| PORT | Rust API / Railway | HTTP listen port. Local Dev Container sets 8000; Railway injects its service port — do not hardcode it. |
| RUST_LOG | Rust API | Tracing filter; local default info. |

The Rust API and legacy Python parity runtime verify OIDC access tokens using asymmetric signing keys from the configured JWKS endpoint. Both require exact issuer and audience validation, reject unsupported signing algorithms, and resolve the configured tenant claim before performing the existing issuer/subject identity lookup, active-user/tenant checks, permission resolution, and transaction-scoped tenant context.

For the ARIMA Supabase integration, the custom access-token hook reads the trusted admin-controlled app_metadata.active_tenant_id value, verifies that it matches an active row in public.arima_tenant_memberships, and emits the validated UUID as a top-level tenant_id claim. Set ARIMA_OIDC_TENANT_CLAIM=tenant_id. Never configure app_metadata.active_tenant_id as the API's tenant claim: it is the hook's trusted input, not its output. Never use user_metadata or a client-supplied tenant value. The emitted tenant UUID must correspond to an existing ARIMA tenant and issuer/subject identity mapping; otherwise the API correctly rejects the request.

The connected ARIMA Supabase project is gjvzghqblfkvdcedyulv (project name arima, PostgreSQL 17.12, ap-southeast-1), matching .env.example. The older cbfuumwdwcnkyrlvryvt reference is historical. This resolves the connected integration target; the production deployment's issuer and environment mapping must still be checked before production use. The connected project's two source-controlled Supabase migrations are recorded as applied. Do not infer production approval or Auth Dashboard hook activation from connector visibility.

The Rust service does not call Supabase's Data API, so SUPABASE_PUBLISHABLE_KEY and SUPABASE_SECRET_KEY are not required. Never add a secret key to Git, frontend variables, image build arguments, or logs. Supabase secret keys bypass RLS and must remain server-only if another trusted service later needs them.

The @supabase/server package is a JavaScript server/Edge runtime library, not a Rust crate. ARIMA's canonical API is Rust/Axum, so do not add npm dependencies or an npm lockfile for this integration. The optional supabase/server AI skill is also unnecessary until a JavaScript Edge Function or API is introduced.

## GitHub Actions

The tracked `.github/workflows/arima-core-qualification.yml` runs on pushes to `arima` and the qualification branch, pull requests targeting `arima`, and manual dispatch. It has two distinct PostgreSQL qualification paths:

1. A disposable Dev Container Compose smoke test creates local-only credentials, validates the Compose model, builds and starts the `app` and PostgreSQL services, runs the in-container bootstrap, and verifies the runtime and migration database roles can connect.
2. A separate ephemeral GitHub Actions PostgreSQL service runs the Alembic upgrade/downgrade/upgrade lineage, least-privilege grants, outbox worker ACL/recovery tests, Rust formatting/Clippy/tests, non-root API and worker image builds, API readiness/fail-closed auth, Python parity tests and backup/restore smoke.

The tenant-hook and RLS ACL workflows use separate disposable PostgreSQL fixtures. Their success proves only the checked-in SQL/ACL behavior against those fixtures; it does not prove a remote Supabase Auth hook activation or membership provisioning. The new `.github/workflows/supabase-cli-migration-qualification.yml` uses the official `supabase/setup-cli` action (pinned action release, stable CLI v3 line) to apply the complete migration chain to a fresh local Supabase database. It has no hosted-project credentials and never runs `supabase db push --remote`. A skipped Preview check is not a deployment.

Check every result against the current PR head SHA. A push run and a pull-request run are separate events; queued, skipped, startup-failed, stale-head or incomplete runs are not passing qualification. Keep PR validation read-only with `contents: read`. Grant `packages: write` only to a separate trusted image-publishing job after release policy is approved. Core CI must not depend on production database URLs, Supabase service-role keys, Render/Vercel tokens or personal access tokens. The PostgreSQL service is ephemeral and discarded with the hosted runner after the job.

The manual GitHub Environments `development` (renamed from the unused `copilot` environment on 2026-12-12) and `staging` are empty and reserved for future manual workflows; neither currently has secrets, variables, protection rules, or deployments. Integration-created environments (surfaced under Render, Railway, or Vercel names such as `main - arima-platform-api-5tmh`) are recreated by those integrations on deployment — do not rename them. GitHub has no environment rename operation; recreating an environment to rename it would lose its secret values, which the API cannot read back.

## Former Render production service (superseded 2026-12-12 by Railway; historical inventory)

As inspected on 2026-12-12, the service arima-platform-api-5tmh tracked `main`, used the Python Dockerfile, and auto-deployed on commits. It had not been migrated to Rust. Production now runs via the Railway production environment (`ARIMA Ops / production`, root Python Dockerfile) per the owner-confirmed cutover below; the inventory in this section is the pre-cutover record. Secret values were not read or changed for this inventory; only public configuration values were checked (see below). The guided decommission to the existing Railway production environment was confirmed by the owner on 2026-12-12 (Railway public URL and health endpoints verified, production variables migrated); the GitHub Environment below was then deleted. Deleting the Render service itself in the Render dashboard remains the owner's step if not already done.

Only after Rust API parity and the release gates pass should the production web service receive:

| Variable | Required value source | Handling |
|---|---|---|
| RUST_DATABASE_URL | Connection string for the approved production database, using a dedicated non-owner NOBYPASSRLS role (set via the Railway service variables, dashboard-only) | Secret; provision from the actual database, never fabricate or commit. |
| SUPABASE_URL | Approved Supabase Auth project URL | Public configuration; verify project ownership and issuer before enabling. |
| SUPABASE_JWKS_URL | Approved Supabase Auth JWKS endpoint | Public HTTPS URL; verify it belongs to the selected issuer. |
| ARIMA_OIDC_ISSUER | Exact issuer URL from the selected production identity provider | Public configuration; must exactly match JWT iss. |
| ARIMA_OIDC_AUDIENCE | API audience registered with that provider | Public configuration; must match JWT aud. |
| ARIMA_OIDC_TENANT_CLAIM | tenant_id for the ARIMA Supabase hook; otherwise the provider's signed tenant UUID claim | Non-secret configuration. The claim must be populated by trusted admin provisioning and match the existing ARIMA tenant/identity mapping. |
| RUST_LOG | Approved operational logging level | Non-secret; info is the conservative default. |
| PORT | Railway platform | Do not hardcode or manually set merely to match a local port; the server binds 0.0.0.0:$PORT. |

Do not add production database resources, roles, secrets, environment groups, or OIDC values until the actual provider/database are selected and the migration/cutover is approved. Earlier plans to leave a tracked Render Blueprint on the Python runtime are superseded: `render.yaml` was removed (#37), and the service is not driven by a tracked Blueprint in this repository (see below). This inventory makes no live Render or GitHub mutation.

### GitHub deployment environment for the Render service

The Render integration maintains a GitHub Environment named `main - arima-platform-api-5tmh` for deployment tracking. `render.yaml` was removed from this repository (#37), so the service is not driven by a tracked Blueprint in this repository; its settings persist in Render (the exact configuration source is not recorded in this public document). Restore a Blueprint only as a deliberate, reviewed change.

Inspected 2026-12-12, categories only (secret values were not read or changed, and exact secret names are not recorded here; keep the exact inventory in private ops records, never in this public repository). This environment was deleted on 2026-12-12 after the owner-confirmed Railway verification below; the inventory that follows is the pre-deletion record:

- Policy: protected branches only, no custom branch policies, no required reviewers, and no wait timer.
- Secrets configured (10, grouped): Docker, GitHub, Railway, Render, and Vercel AI Gateway deployment/publishing tokens; one AI provider key; and Supabase secret keys.
- Variables configured (4): `SUPABASE_DATA_API`, `SUPABASE_JWKS_URL`, `SUPABASE_PUBLISHABLE_KEY`, `SUPABASE_URL`.
- Alignment verified at inspection: `SUPABASE_URL` and `SUPABASE_JWKS_URL` match the connected project `gjvzghqblfkvdcedyulv` and its OIDC discovery `issuer`/`jwks_uri`; the publishable key is present in `sb_publishable_` format (value not recorded); the live service returned HTTP 200 from `/health/live` and `/health/ready`.
- No tracked workflow currently references this environment or its secrets, so treat these secrets as dormant. Do not attach a workflow job to this environment without first splitting secrets by least privilege and adding required reviewers, because the environment currently has no approval gate.
- The Supabase secret entries and the `SUPABASE_DATA_API` variable are not part of the contract above; confirm their owner and purpose before relying on them or removing them.

### Guided cutover: Render to Railway (owner-confirmed 2026-12-12; GitHub environment removed)

Decision after the 2026-12-12 Railway check: the replacement target is the **existing Railway production environment** (project `64664fbe…`, GitHub Environment `ARIMA Ops / production`), not a new service. Railway already auto-deployed `main` (`d4fabd7`) there successfully on 2026-12-11. Its two development environments failed their 2026-12-11 deployments with no reason exposed through GitHub, and GitHub reports only the Railway project URL — not the service's public domain. The owner confirmed on 2026-12-12 that the steps below were completed and verified in the dashboards, and authorized deleting the GitHub Render environment; no secret values were read back through the GitHub API (Railway/Render tokens are not available to this repository's tooling).

1. In the Railway dashboard for `ARIMA Ops / production`, confirm the service has a public domain/URL, then check `<railway-url>/health/live` (expect `alive`) and `<railway-url>/health/ready` (expect `ready`).
2. Open the failed `ARIMA Ops / development` and `arima / development` deployment logs and record the failure cause; do not decommission Render until the cause is understood not to affect production.
3. Copy the production variables from the Render service settings to the Railway production service, dashboard to dashboard only (never commit values or paste them into tickets/chat). For the current Python runtime these include `DATABASE_URL`, `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, and `ARIMA_OIDC_TENANT_CLAIM` if set, plus any other variables present on the Render service. Do not set `PORT` manually; Railway injects it and the app binds `${PORT:-10000}`. The `RUST_*` variables in the table above belong to the separate, later Rust cutover.
4. To manage Railway as code, use Railway Infrastructure as Code from a terminal with the Railway CLI authenticated (`railway login`, `railway link`, `railway config pull`, then `railway config plan` and review) so `.railway/railway.ts` is generated from the live project with secret values preserved server-side. Do not hand-author that file blind — on apply, omitted resources are deleted. Do not add `railway.toml`: config-as-code is deprecated, is hard-stopped on 2027-01-01, and new services cannot opt into it.
5. Smoke-test the Railway URL (health endpoints plus an authenticated request with a test tenant) and only then switch any custom domain/DNS from Render to Railway. Keep the Render service intact during the observation window; rollback before step 6 is reverting the domain/DNS.
6. Decommission in this order: delete the Render service in the Render dashboard (owner step, if not already done); confirm any needed secret values were first migrated by the owner into Railway or the approved secret store (the GitHub API cannot read secret values back); then delete the GitHub Environment `main - arima-platform-api-5tmh` and remove obsolete Render tokens from secret stores. The GitHub Environment deletion was completed on 2026-12-12 after the owner confirmed steps 1-5.

## Frontend configuration contract

There is no frontend source tree in the current repository. When a frontend is added, expose only a public API origin/prefix such as VITE_API_BASE_URL=https://approved-api-host.example/api/v1. Never place database URLs, OIDC client secrets, private signing keys, Render/GitHub tokens, or service credentials in VITE_* variables. Obtain user access tokens through the selected OIDC client flow and send them as Authorization: Bearer <access-token>.

Until an actual frontend origin and hosting topology exist, do not add wildcard CORS. Prefer a same-origin reverse proxy; otherwise configure a strict allow-list for the confirmed frontend origin.

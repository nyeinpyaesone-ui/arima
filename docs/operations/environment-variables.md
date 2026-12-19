# ARIMA environment and secret contract

This file is the repository's configuration inventory. Keep secret values out of Git, workflow YAML, logs, build arguments, frontend bundles, and Notion.

## Security rules for every environment

- Store credentials only in an approved secret manager or the hosting platform's encrypted runtime-secret facility. Never put production credentials in .env.example, repository variables, build arguments, container layers, browser assets, issue/PR comments, chat transcripts or public documentation.
- Treat any credential accidentally committed or logged as compromised: revoke or rotate it at its issuer, update the approved secret store, and review access logs. Deleting exposed text does not revoke a credential.
- Database API and worker identities must be dedicated, non-superuser, non-owner and NOBYPASSRLS, with only required schema/table/function privileges. Keep migration ownership separate and unavailable to API/worker processes. Qualify actual PostgreSQL role attributes and grants; a URL username alone is not proof of least privilege.
- Require encrypted database transport with certificate and hostname verification in hosted environments. Do not weaken TLS verification to make a connection succeed. Local disposable development may use its isolated Compose network.
- JWT validation must use an explicit asymmetric algorithm allow-list supported by the selected issuer; reject none, unexpected algorithms/key types, invalid signatures, expired/not-yet-valid tokens, wrong issuer/audience and malformed required claims. Resolve signing keys only from the configured trusted HTTPS JWKS endpoint, handle key rotation safely, and never accept client-provided tenant or authorization values. Never log bearer tokens or raw credentials.
- Tenant identity comes only from a verified signed claim and must be checked against the API's issuer/subject/tenant identity mapping and active tenant state. Apply tenant context transaction-locally for every tenant-scoped database transaction; never persist tenant context on pooled sessions.
- Restrict CORS to confirmed browser origins. Do not use wildcard origins with credentialed requests. Any browser-delivered configuration or value embedded in web assets must be assumed visible to every user.
- Treat external LLM endpoints and model output as untrusted. Do not accept provider URLs from end users; enforce HTTPS and outbound network policy for remote endpoints, bound timeouts/response sizes, and keep provider credentials server-side.

These are security requirements, not proof that every deployment currently satisfies them. Verify implementation, effective database grants, issuer configuration and exact-head tests before claiming qualification.

## Local development

Run ./scripts/dev-env-setup.sh. It creates the ignored `.devcontainer/.env` with independently generated random local-only passwords. If the legacy root `.env` exists, the setup script migrates it without changing credentials. If a persisted ARIMA database volume exists but neither credential file is available, setup fails closed rather than generating a password that cannot authenticate to the existing database. `ARIMA_DB_HOST_PORT` defaults to 5432 and controls only the host-published port; container-to-container URLs always use `db:5432`. Passwords must use URI-unreserved characters because they are embedded in local connection URLs. The checked-in .env.example documents the names and URL formats; its placeholder values are not credentials.

| Variable | Consumer | Purpose / source |
|---|---|---|
| ARIMA_DB_NAME | local Compose | Local database name; default arima_dev. |
| ARIMA_DB_ADMIN_USER, ARIMA_DB_ADMIN_PASSWORD | local Compose/bootstrap only | Disposable local bootstrap administrator. Never place this identity in an API service. |
| ARIMA_DB_RUNTIME_USER, ARIMA_DB_RUNTIME_PASSWORD | local Compose/bootstrap | Dedicated non-owner NOBYPASSRLS application role. |
| ARIMA_DB_MIGRATOR_USER, ARIMA_DB_MIGRATOR_PASSWORD | local Compose/bootstrap | Separate migration-owner role. Do not expose it to the API process. |
| ARIMA_DB_OUTBOX_PASSWORD | local Compose/bootstrap | Dedicated outbox worker role credential; separate from the API and migration roles. |
| ARIMA_DB_ADMIN_URL | local bootstrap/tests | Admin connection; used only by the local setup script and test fixtures. |
| DATABASE_URL | legacy Python parity runtime | Async PostgreSQL URL using arima_runtime; never the migration URL. |
| RUST_DATABASE_URL | Rust API | PostgreSQL URL using arima_runtime; primary Rust connection setting. |
| MIGRATION_DATABASE_URL | Alembic | Synchronous PostgreSQL URL using arima_migrator; schema changes only. |
| ARIMA_OUTBOX_DATABASE_URL | outbox worker | PostgreSQL URL using arima_outbox_worker; not exposed to the API or migration processes. |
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

The connected ARIMA Supabase project is gjvzghqblfkvdcedyulv (project name arima, PostgreSQL 17.12, ap-southeast-1), matching .env.example. The older cbfuumwdwcnkyrlvryvt reference is historical. Project identifiers and public issuer/JWKS URLs are configuration, not credentials; never publish access tokens, database URLs, passwords or secret keys. The production deployment's issuer and environment mapping must be checked before production use. The connected project's two source-controlled Supabase migrations are recorded as applied. Do not infer production approval or Auth Dashboard hook activation from connector visibility.

The Rust service does not call Supabase's Data API, so SUPABASE_PUBLISHABLE_KEY and SUPABASE_SECRET_KEY are not required. Never add a secret key to Git, frontend variables, image build arguments, or logs. Supabase secret keys bypass RLS and must remain server-only if another trusted service later needs them.

The @supabase/server package is a JavaScript server/Edge runtime library, not a Rust crate. ARIMA's canonical API is Rust/Axum, so do not add npm dependencies or an npm lockfile for this integration. The optional supabase/server AI skill is also unnecessary until a JavaScript Edge Function or API is introduced.

## GitHub Actions

The tracked `.github/workflows/arima-core-qualification.yml` runs on pushes to `main` and `arima`, pull requests targeting `arima` or `main`, merge queues, and manual dispatch, and is also invoked by the release workflow through `workflow_call`. The reusable workflow checks out the run's event ref instead of taking a `ref:` input (CodeQL's `actions/cache-poisoning` model flags an explicit `ref` in a `workflow_call` workflow); release dispatch therefore targets the tag ref, and `release.yml` validates the tag pattern and dispatch ref before checking out `refs/tags/<validated tag>`. Its required `Rust compile and release build` job installs a pinned, checksum-verified `actionlint` release and lints every workflow before merge. It has two distinct PostgreSQL qualification paths:

1. A disposable Dev Container Compose smoke test creates local-only credentials, validates the Compose model, builds and starts the `app` and PostgreSQL services, runs the in-container bootstrap, and verifies the runtime and migration database roles can connect.
2. A separate ephemeral GitHub Actions PostgreSQL service runs the Alembic upgrade/downgrade/upgrade lineage, least-privilege grants, outbox worker ACL/recovery tests, Rust formatting/Clippy/tests, non-root Python runtime, Rust API and outbox worker image builds with runtime-security validation, API readiness/fail-closed auth, Python parity tests and backup/restore smoke.

The tenant-hook and RLS ACL workflows both call `.github/workflows/reusable-supabase-disposable-postgres.yml` with a strictly validated regular non-symlink script path under `scripts/qualification/` against separate disposable PostgreSQL fixtures. Their success proves only the checked-in SQL/ACL behavior against those fixtures; it does not prove a remote Supabase Auth hook activation or membership provisioning. The `.github/workflows/supabase-cli-migration-qualification.yml` workflow downloads a pinned, checksum-verified Supabase CLI release and applies the complete migration chain to a fresh local Supabase database. It has no hosted-project credentials and never runs `supabase db push --remote`. A skipped Preview check is not a deployment.

Check every result against the current PR head SHA. A push run and a pull-request run are separate events; queued, skipped, startup-failed, stale-head or incomplete runs are not passing qualification. Keep PR validation read-only with `contents: read`. Pre-merge validation compiles, tests, lints workflows, and builds all three container images (root Python runtime, Rust API and outbox worker) with non-root runtime checks without authenticating to or pushing to GHCR. Trusted non-PR events must pass the hosted `Rust compile and release build` and `Rust and PostgreSQL qualification` jobs plus `trusted-gate` before publishing; PR and merge-group events never publish. Trusted manual dispatch reaches `trusted-gate` only from `main`/`arima` or a release `refs/tags/v*` run invoked by `release.yml`. All jobs run on GitHub-hosted `ubuntu-24.04` runners and rely only on GitHub Actions caches and fresh runner state. `.github/workflows/reusable-container-publish.yml` is the single publishing implementation: the tag-driven release `docker-publish` job calls it for versioned tags after qualification, while `main` pushes do not publish or auto-deploy. The release `docker-publish` call site grants job-scoped `packages: write`, and it never runs for pull requests. The reusable publisher validates that tags target the current repository's `arima-rust-api`/`arima-outbox-worker` GHCR paths, builds candidate images locally and scans them with checksum-pinned Trivy before pushing any tag, pushes via buildx with SBOM/provenance attestations, verifies each pushed tag resolves to the reported registry digest, and records digests in the run summary. The staging deploy job consumes passed publisher digests or resolves the manual-dispatch `image-tag`, then re-scans the exact digests before applying. It runs only on manual `workflow_dispatch` of `kubernetes-staging-manifest-validation.yml` on `main` (`deploy=true`, `confirm=arima-staging`, `image-tag=<published tag>`) or a `workflow_call` caller passing digests. Workflow tooling versions are checksum-pinned (actionlint, Trivy and Supabase CLI), and container images in workflows, scripts, Dockerfiles and Compose are pinned by tag and digest. Core CI must not depend on production database URLs, Supabase service-role keys, Render/Vercel tokens or personal access tokens. All CI jobs run on ephemeral GitHub-hosted runners; service containers and workspace state are discarded after each job.

The manual GitHub Environments `development` (renamed from the unused `copilot` environment on 2026-12-12) and `staging` currently have no secrets, variables, or deployments. `development` has no protection rules; `staging` has a deployment branch policy restricted to `main` and is bound to the Kubernetes staging deploy job, which runs only on manual dispatch or a `workflow_call` caller. Configure the environment secret `KUBE_CONFIG_STAGING` (base64-encoded staging kubeconfig) and variable `STAGING_KUBE_CONTEXT` before dispatching; without them the deploy job fails closed without applying manifests. Integration-created environments (surfaced under Render, Railway, or Vercel names such as `main - arima-platform-api-5tmh`) are recreated by those integrations on deployment — do not rename them. GitHub has no environment rename operation; recreating an environment to rename it would lose its secret values, which the API cannot read back.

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

Historical inspection metadata was removed from this public document because publishing secret counts, secret categories, token-provider inventories and dormant-secret details increases operational exposure without helping configure the application. Keep any exact inventory in private operations records with restricted access. Secret values must never be read back into chat, tickets or source control. Any dormant or obsolete credentials should be revoked at their issuer after confirming they are no longer used. The environment was deleted on 2026-12-12 after the owner-confirmed Railway verification below.

### Guided cutover: Render to Railway (owner-confirmed 2026-12-12; GitHub environment removed)

The owner confirmed on 2026-12-12 that the existing Railway production environment (project `64664fbe…`, GitHub Environment `ARIMA Ops / production`) was verified and its production variables were migrated from Render; the GitHub Render environment was then deleted. This is a historical completion record, not a current live health check. Do not repeat migration or decommission steps without fresh owner authorization and verification. The recorded production runtime at the time was Python; this is not evidence of Rust production parity or approval to cut over to Rust. The prior check recorded a successful `main` deployment (`d4fabd7`) on 2026-12-11; the two development environments had failed deployments whose causes were not available from GitHub.

For any future hosting migration, verify the target service, environment, public domain and runtime directly in the hosting dashboard; inspect failed deployment logs; migrate credentials dashboard-to-dashboard or through an approved secret manager only; verify required variable names and issuer/audience alignment without exposing values; smoke-test health endpoints and an authenticated request using a dedicated test tenant; and retain the previous service during an observation window. Review the provider's complete infrastructure-as-code plan for destructive changes before applying it. Decommission only after owner approval, confirmed secret migration, and documented rollback/retention requirements; revoke obsolete tokens at their issuer.

## Frontend configuration contract

The current browser UI is vanilla HTML/CSS/JavaScript under `web/`, embedded in and served by the Rust API at `/app/`; it is not a separate Vite application and has no `VITE_*` build-time configuration. The browser may receive only public configuration such as an approved API origin. Never embed database URLs, OIDC client secrets, private signing keys, provider API keys, hosting tokens or service credentials in `web/`, HTML, JavaScript, CSS, source maps or container assets. Obtain user access tokens through the selected OIDC client flow and send them as `Authorization: Bearer <access-token>`; do not store bearer tokens in URLs or log them.

Until a separate frontend origin and hosting topology are explicitly approved, do not add wildcard CORS. Prefer the current same-origin `/app/` deployment; otherwise configure a strict allow-list for the confirmed frontend origin. Any future Vite-based frontend must treat every `VITE_*` value as public and must not receive server secrets.

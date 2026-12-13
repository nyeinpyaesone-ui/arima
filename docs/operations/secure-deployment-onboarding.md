# Secure deployment onboarding

This guide defines the repository-side setup boundary for ARIMA. It does not authorize a production deployment, database migration, identity-provider mutation, or runtime cutover.

## 1. Keep the existing runtime boundary

- Rust/Axum is the canonical API target; the Python/FastAPI application remains the compatibility and behavioral-parity reference until documented cutover gates pass.
- PostgreSQL remains the source of business and financial truth. Keep the existing Alembic migration lineage; do not introduce a second migration system.
- Keep the existing Vercel project and the Railway production environment (`ARIMA Ops / production`; Python runtime since the owner-confirmed 2026-12-12 cutover from the former Render service) unchanged until a separately reviewed migration and cutover plan is approved. Do not repoint production traffic as part of onboarding.
- Redis is optional coordination/cache infrastructure, never the durable queue or financial source of truth.
- The AppDeploy onboarding companion is separate from the product runtime; do not add a second frontend or runtime to this repository without an accepted architecture decision.

## 2. GitHub Actions baseline

- Keep workflow permissions least-privilege. Qualification workflows need read-only repository contents; add write permissions only to the individual job that demonstrably requires them.
- Pin third-party actions to reviewed full commit SHAs and retain a human-readable version comment.
- Set job timeouts, use concurrency cancellation for superseded branch runs, and set persist-credentials: false on checkout unless a later step explicitly needs authenticated Git operations.
- Never pass production credentials to pull-request jobs, fork contributions, build steps, or browser bundles.
- Run Rust qualification on pushes to main, pull requests targeting main, and merge-queue requests. A skipped trigger is not a passing qualification.
- Treat startup_failure with zero jobs as infrastructure/runner evidence, not as a source-code test failure.
- Keep CI qualification workflows independent of deployment Environments. Do not attach `main`, `staging`, or `production` to Rust, Supabase, PHP, or other test-only jobs merely to make environment secrets available.

## 3. GitHub Environments and secrets

Never commit secret values to Git, workflow YAML, issue/PR text, build arguments, logs, artifacts, frontend environment variables, or this guide.

Use GitHub repository/environment Secrets for sensitive values and Variables only for non-sensitive configuration. Prefer environment-scoped values over repository-wide secrets when a deployment job targets a specific environment.

### 3.1 Inventory existing environments before changing them

In GitHub, open **Settings → Environments** and record for each existing entry:

- Exact environment name.
- Deployment branch/tag restrictions.
- Required reviewers and any wait timer.
- Whether administrators can bypass protection rules.
- Secret names and variable names only; never copy or disclose values.
- Which workflow jobs reference the environment (search the repository for `environment:`).

Do not rename, delete, repurpose, or populate an existing environment until this inventory is reviewed. In particular, an existing environment named `main` is not automatically a production environment and must not be assumed to be one. Preserve its current configuration until its purpose and consumers are confirmed.

### 3.2 Intended future environment separation

| Environment | Intended use | Required boundary |
| --- | --- | --- |
| `staging` | Controlled pre-production deployment and qualification | Restrict deployments to the approved release branch or protected `main`; require an independent reviewer where supported. Use staging-only credentials and disposable/test data. |
| `production` | Explicitly approved production release | Separate credentials, stronger approval, protected deployment refs, and a documented rollback/forward-recovery procedure. Do not create or populate it during routine onboarding. |

Create or configure `staging` only when a reviewed staging deployment workflow and target service are ready. Configure `production` only through a separate production-readiness approval. Do not create a placeholder workflow or attach an environment to a test workflow.

### 3.3 Future deployment workflow requirements

For a future deployment workflow:

1. Use a dedicated job with an explicit `environment: staging` binding. Keep test and qualification jobs unbound.
2. Restrict staging deployment branches to the approved release branch or protected `main`.
3. Add required reviewers and wait timers where supported by the repository plan and risk policy.
4. Add only exact credentials required by the deployment integration through GitHub Settings → Environments → staging → Environment secrets. Do not copy secret values into chat, source files, workflow inputs, or logs.
5. Prefer short-lived OIDC federation to a cloud provider over long-lived cloud access keys when the target provider supports it. Scope trust to this repository, environment, and approved ref.
6. Keep production credentials in a separate production Environment with stronger approval requirements. Do not create or populate it as part of onboarding.
7. Mask and avoid printing sensitive values; pass them only to the specific deployment step through its environment.
8. Rotate any credential suspected of exposure and review the associated audit trail.

The application runtime contract is documented in `environment-variables.md`. Keep the PostgreSQL runtime identity separate from the migrator and bootstrap administrator. Never expose `MIGRATION_DATABASE_URL`, `ARIMA_DB_ADMIN_URL`, or provider API keys to browser code.

## 4. Release gates before production

A green workflow is necessary but not sufficient. Require exact-commit Rust formatting, locked metadata, all-target/all-feature compilation, Clippy with warnings denied, PostgreSQL-backed tests, migration upgrade/downgrade/re-upgrade, tenant/RLS verification, API contract checks, authenticated browser E2E, outbox recovery, backup/restore rehearsal, and independent security/domain/accounting review.

No production migration, hosted Supabase mutation, Vercel/Railway production replacement, or Rust runtime cutover is authorized by this onboarding configuration. Obtain separate approval after staging evidence and rollback/forward-recovery review.

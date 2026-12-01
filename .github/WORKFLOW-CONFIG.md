# GitHub Actions configuration

## Workflow inventory

The repository has two workflow files and one reusable local composite action.

- `.github/workflows/ci.yml` is the authoritative qualification workflow. It runs for pull requests targeting `main`, pushes to `main`, manual dispatch, and reusable `workflow_call`.
- `.github/actions/setup-arima-python/action.yml` centralizes the Python 3.12.13 setup, pip cache key, and optional installation of `requirements-dev.txt`. The Python parity and Rust qualification jobs use the same toolchain action.
- `.github/workflows/ai-docker-tooling.yml` qualifies the root Python compatibility image on relevant Docker/application changes. Its manual-only jobs provide optional Vercel AI Gateway, Ollama, plugin analysis, OpenCode, cagent, GHCR publishing, and AWS Ollama provisioning. These optional tasks do not replace core CI.

### Core qualification jobs

- `workflow-lint`: runs actionlint against workflow and composite-action definitions, including embedded shell.
- `test`: validates bootstrap/environment contracts, Compose configuration, Python lint, Alembic migrations, and pytest on isolated PostgreSQL 18.
- `rust-api`: bootstraps isolated PostgreSQL admin/runtime/migrator roles, applies migrations and least-privilege grants, runs Python parity checks, and qualifies Rust formatting, Clippy, and tests using Rust 1.88.
- `rust-container-image`: builds the Rust image and checks `/health/live` plus database-backed `/health/ready` against an isolated PostgreSQL service.
- `supabase-hook`: applies the tenant-claim migration to disposable PostgreSQL 17 and tests valid claims, subject binding, suspended memberships, malformed tenants, and role privileges. It does not connect to or mutate the remote Supabase project.
- `devcontainer-smoke`: builds the repository Dev Container Compose stack, provisions local database roles, applies migrations, runs parity tests, and checks the Python API readiness endpoint at `http://127.0.0.1:8000/health/ready`.

The root Python API container is qualified separately by the AI/Docker workflow at `/health/live` and `/health/ready` through host port `18080`. The Rust container smoke test uses host port `18081`; both are ephemeral runner-local endpoints.

## Triggers and concurrency

- Core CI runs automatically for PRs targeting `main` and pushes to `main`. Feature branch commits are qualified by the PR event; there is no duplicate feature-branch push trigger.
- Core CI exposes `workflow_call` for reuse by another workflow.
- Manual dispatch is provided for operator-requested full qualification. GitHub only exposes `workflow_dispatch` once the workflow file is present on the repository's default branch.
- The AI/Docker workflow runs automatically only when its root Python image inputs change: `Dockerfile`, `requirements.txt`, `app/**`, or the workflow itself.
- CI concurrency is scoped per PR number or branch reference. Superseded automatic runs may be cancelled; manually dispatched qualification runs are not cancelled by subsequent runs.

## Permissions and credentials

- Core CI has repository read access only. The checkout action does not persist its token in local Git configuration.
- The GHCR publisher is the only job with `packages: write`; it is manual and restricted to `main`.
- AWS provisioning is manual, restricted to `main`, bound to the `ollama-deploy` environment, and requires the explicit `DEPLOY` confirmation plus an existing Terraform state bucket and environment credentials.
- PostgreSQL credentials are ephemeral test-only values scoped to GitHub-hosted jobs.
- No production database, Supabase service-role key, Render credential, or personal access token is required by core CI.

## Runtime and deployment boundary

- The root `Dockerfile` remains the active Python compatibility runtime until the Rust implementation reaches API, OIDC/JWKS, RBAC, tenant RLS, audit, idempotency, accounting, inventory, and recovery parity.
- `rust-api/Dockerfile` is built and smoke-tested in CI; this does not switch the live Render service to Rust.
- `render.yaml` describes deployment policy. A repository file change does not by itself mutate the existing live Render service.
- Do not change live Render services, secrets, databases, branch protection, or deployment targets as part of routine CI maintenance.

## Codespaces prebuilds

Prebuild configuration is a repository Settings action, not a workflow. Configure it under **Settings → Codespaces → Prebuilds** only after the Dev Container definition and exact-head CI are stable, then verify a newly created Codespace actually uses the prebuild.

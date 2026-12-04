# GitHub Actions configuration status

## Current branch status

The default `arima` branch previously had no active files under `.github/workflows/`. This branch restores a single core qualification workflow at `.github/workflows/arima-core-qualification.yml`.

- Pull requests targeting `arima` and pushes to `arima` run the repository's existing `scripts/dev-env-setup.sh` qualification path.
- The workflow has read-only repository permissions, disposable Compose PostgreSQL credentials generated locally by the setup script, and no production secrets.
- It runs Alembic upgrades, Python parity checks, runtime-role security verification, Rust formatting, Clippy and Rust tests as defined by the setup script.
- It does not publish images, provision cloud resources, mutate remote databases, or deploy.
- Do not report a commit as CI-qualified until the exact-head workflow run and every required job have completed successfully.

## Required qualification workflow (when explicitly restored)

The intended core qualification workflow should include:

- Workflow linting for YAML, action references, embedded shell and composite actions.
- Python compatibility tests, Alembic migration checks and isolated PostgreSQL tests.
- Rust formatting, Clippy, unit tests and database integration tests.
- Rust container build and live/readiness smoke checks against disposable PostgreSQL.
- Supabase tenant-claim hook tests against disposable PostgreSQL only.
- Dev Container build, migration, parity and readiness smoke tests.

Optional AI, provider, package-publishing and cloud-provisioning jobs must remain separate from core qualification. Core CI must not require production credentials.

## Permissions and credentials

- Core CI should have repository read access only unless a specific job requires more.
- GHCR publishing, if restored, must be a separate manual job restricted to the intended protected branch and package-write permission.
- Cloud provisioning must be manual, explicitly confirmed, and isolated behind its own environment.
- PostgreSQL credentials used by tests must be disposable and job-scoped.
- Core CI must not require production database, Supabase service-role, Render, Vercel or personal access token secrets.

## Runtime and deployment boundary

- The root Python API remains the compatibility runtime until Rust reaches API, OIDC/JWKS, RBAC, tenant RLS, audit, idempotency, accounting, inventory and recovery parity.
- `rust-api/Dockerfile` can be built and smoke-tested without switching the live Render service to Rust.
- A repository file change does not itself authorize a live deployment.
- Do not change live services, secrets, databases, branch protection or deployment targets as part of routine code qualification.

## Codespaces prebuilds

Prebuild configuration is a repository Settings action, not a workflow. Configure it under **Settings → Codespaces → Prebuilds** only after the Dev Container definition and exact-head qualification are stable, then verify that a newly created Codespace actually uses the prebuild.

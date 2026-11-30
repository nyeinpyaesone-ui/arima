# GitHub Actions configuration

## Single validation workflow

`.github/workflows/ci.yml` is the repository's single required validation workflow. It owns:

- Python compatibility lint, migrations, and tests while the Rust port is incomplete.
- Rust formatting, Clippy, and tests.
- The Dev Container Compose smoke test, including PostgreSQL startup, role bootstrap, migrations, parity tests, and API readiness.

The Dev Container smoke job builds `.devcontainer/Dockerfile` directly. A separately published GHCR Dev Container image is not consumed by `devcontainer.json`, Codespaces, or CI, so image-publishing automation is intentionally not maintained.

## Permissions and secrets

- CI uses the automatically issued `GITHUB_TOKEN` with read-only repository permissions.
- PostgreSQL credentials are ephemeral test-only values scoped to GitHub-hosted jobs.
- No production database, OIDC, Render, or registry credentials are required by the validation workflow.
- Do not add personal access tokens or production secrets to CI.

## Runtime and deployment boundary

- The root `Dockerfile` remains the active Python compatibility runtime until Rust reaches API, OIDC/JWKS, RBAC, tenant RLS, audit, idempotency, accounting, inventory, and recovery parity.
- `render.yaml` describes the Render service and its checks-passing deploy policy. A repository file change does not itself mutate the existing live Render service.
- Do not change the live Render service, secrets, database, or deploy target without a separately reviewed and approved operation.

## Codespaces prebuilds

Prebuild configuration is a repository Settings action, not a workflow. Configure it under **Settings → Codespaces → Prebuilds** only after the Dev Container definition and exact-head CI are stable, then verify a newly created Codespace actually uses the prebuild.

# GitHub Actions configuration

## Workflow inventory

The repository currently has two workflow files with different purposes:

- `.github/workflows/ci.yml` is the core PR/push validation workflow. It owns:

- `test`: Python compatibility lint, migrations, and tests while the Rust port is incomplete.
- `rust-api`: Rust formatting, Clippy, and tests plus isolated PostgreSQL runtime-role connectivity.
- `supabase-hook`: isolated PostgreSQL execution of the tenant-claim hook migration and fail-closed authorization tests.
- `devcontainer-smoke`: Dev Container Compose startup, PostgreSQL role bootstrap, migrations, parity tests, and API readiness.

The Dev Container smoke job builds `.devcontainer/Dockerfile` directly. A separately published GHCR Dev Container image is not consumed by `devcontainer.json`, Codespaces, or CI, so a separate Dev Container image publisher is not maintained.

- `.github/workflows/ai-docker-tooling.yml` is a path-filtered Docker qualification workflow and an opt-in manual workflow for AI tools, GHCR image publishing, and a potentially billable AWS Ollama deployment. Its optional jobs do not replace the four core CI jobs. Do not dispatch `deploy_ollama` or `docker-publish` without a separate explicit authorization and verified credentials/state.

## Concurrency

The core CI workflow runs on pull requests and pushes to `main` / `feat/arima-platform-core`. The AI/Docker workflow runs automatically only for its declared path filters on `main` pushes and PRs targeting `main`; its other jobs require manual `workflow_dispatch` inputs. A skipped path-filtered workflow is not evidence that the four core CI jobs passed.

CI concurrency groups include the GitHub event name as well as the PR head repository/branch identity. This prevents a `push` run and its corresponding `pull_request` run from cancelling one another. Superseded runs of the same event type and branch may still be cancelled; validation gates are unchanged.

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

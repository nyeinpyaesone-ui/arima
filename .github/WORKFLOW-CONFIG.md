# GitHub Actions configuration

## GitHub-native configuration

The workflows use GitHub Actions, GitHub-hosted Ubuntu runners, the automatically issued `GITHUB_TOKEN`, and GitHub Container Registry (GHCR). Workflow steps use:
- `actions/checkout@v6`
- `actions/setup-python@v7.1.0`
- `docker/build-push-action@v7.4.0`

The Docker build action builds the devcontainer image. Pull-request validation builds without publishing; push and manual runs publish to GHCR. Registry authentication uses the automatically issued `GITHUB_TOKEN` and the publish job's narrowly scoped `packages: write` permission.

## Required secrets

No custom repository secrets are required.

- `GITHUB_TOKEN`: automatically issued by GitHub Actions. Only the image-publishing job receives `packages: write`; CI and pull-request validation remain read-only.
- Never add a manually copied personal access token, production database password, OIDC private key, or provider credential for these workflows.

## Repository variables

No custom repository variables are required. Values are defined in the workflow:
- Registry: `ghcr.io`
- Package: `ghcr.io/nyeinpyaesone-ui/arima-devcontainer`
- Immutable tag: `sha-<commit-sha>`
- Moving branch tags: `main` and `feature`

## Workflow behavior

- Pull requests build the image without publishing it and without package-write permission.
- Pushes to `main` or `feat/arima-platform-core` publish immutable SHA and branch tags.
- `workflow_dispatch` rebuilds from the selected branch.
- Package publication authenticates with the ephemeral `GITHUB_TOKEN`.
- Ensure the GHCR package grants this repository Actions access. If the package is private, configure read access for intended devcontainer users.

## Application runtime configuration

Application database and OIDC settings are separate from CI image publishing. Do not populate them with fabricated values. Obtain production values from the actual provisioned database and identity provider, then store credentials as GitHub Actions secrets or environment secrets as appropriate.

## Devcontainer

Configuration: `.devcontainer/devcontainer.json`. The Dockerfile provides Python 3.12, Git, curl, CA certificates, and the PostgreSQL client. Project Python dependencies are installed by `postCreateCommand`.

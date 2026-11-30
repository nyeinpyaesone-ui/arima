# GitHub Actions configuration

## Required secrets

No custom repository secrets are required for the current CI or devcontainer image workflows.

- `GITHUB_TOKEN`: automatically issued by GitHub Actions for each run. The devcontainer publishing job requests only the `packages: write` permission it needs. Do not create a manually copied personal access token.

Do not store Docker Hub credentials, personal access tokens, database passwords, OIDC private keys, or production credentials in workflow files.

## Repository variables

No custom repository variables are required. The image registry and image name are derived from the repository at runtime:

- Registry: `ghcr.io`
- Image: `ghcr.io/nyeinpyaesone-ui/arima-devcontainer`
- Immutable build tag: `sha-<commit-sha>`
- Moving tags: `main` and `feature`

## Workflow behavior

- Pull requests build the devcontainer image without publishing it.
- Pushes to `main` or `feat/arima-platform-core` publish the image to GHCR.
- `workflow_dispatch` supports a manual rebuild from the selected branch.
- Package publication uses the ephemeral `GITHUB_TOKEN`; no long-lived registry credential is needed.
- Ensure the GHCR package is linked to this repository and grant intended users read access if the package is private.

## Devcontainer

Open the repository in a Dev Container. The configuration is in `.devcontainer/devcontainer.json`; its Dockerfile installs Python 3.12, Git, curl, CA certificates, and the PostgreSQL client. Project Python dependencies are installed by `postCreateCommand`.

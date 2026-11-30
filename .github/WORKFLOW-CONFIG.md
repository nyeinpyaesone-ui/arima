# GitHub Actions configuration

## GitHub-native configuration

The workflows use GitHub Actions, GitHub-hosted Ubuntu runners, the automatically issued `GITHUB_TOKEN`, and GitHub Container Registry (GHCR). Workflow steps use only GitHub-maintained actions:
- `actions/checkout`
- `actions/setup-python`

Container build, login, and push use the Docker CLI already available on the GitHub-hosted Ubuntu runner. No third-party Actions are invoked.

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

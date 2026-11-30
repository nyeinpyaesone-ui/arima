# GitHub Actions configuration

## GitHub-native configuration

The workflows use GitHub Actions, GitHub-hosted Ubuntu runners, the automatically issued `GITHUB_TOKEN`, and GitHub Container Registry (GHCR).

- `actions/checkout@v6` checks out the source.
- `actions/setup-python@v7.1.0` provisions Python for CI.
- `docker/setup-buildx-action@v4.4.1` provisions Buildx.
- `docker/login-action@v4.8.0` authenticates the publishing job to GHCR.
- `docker/metadata-action@v6.2.0` generates image tags and OCI labels.
- `docker/build-push-action@v7.4.0` builds the devcontainer image and publishes it on trusted branch pushes or manual runs.

## Registry permissions and secrets

No custom repository secrets are required.

- `GITHUB_TOKEN` is automatically issued by GitHub Actions.
- Only the image-publishing job receives `packages: write`; CI and pull-request validation remain read-only.
- Never add a manually copied personal access token, production database password, OIDC private key, or provider credential for these workflows.

## Image naming

- Registry: `ghcr.io`
- Package: `ghcr.io/nyeinpyaesone-ui/arima-devcontainer`
- Immutable tag: `sha-<commit-sha>`
- Moving branch tags: `main` and `feature`
- Pull requests build without publishing.

## Deliberately excluded actions

- `docker/bake-action`: no Bake definition or multi-target build is present; a single Dockerfile is built with `build-push-action`.
- `redhat-actions/push-to-registry`: a Podman-based alternative publisher; redundant with the Docker Buildx publishing path here. The verified action owner is `redhat-actions`, not `docker` or `ghcr`.
- `GitTools/actions`: GitVersion/GitReleaseManager tooling; not required by the current Python API/devcontainer build.
- `actions/add-to-project`: requires a specified GitHub Project and a token with project-write access. No project automation is configured for this PR.

Do not add duplicate publisher or Bake steps merely to increase the number of actions.

## Application runtime configuration

Application database and OIDC settings are separate from CI image publishing. Do not populate them with fabricated values. Obtain production values from the actual provisioned database and identity provider, then store credentials as GitHub Actions secrets or environment secrets as appropriate.

## Devcontainer

Configuration: `.devcontainer/devcontainer.json`. The Dockerfile provides Python 3.12, Git, curl, CA certificates, and the PostgreSQL client. Project Python dependencies are installed by `postCreateCommand`.

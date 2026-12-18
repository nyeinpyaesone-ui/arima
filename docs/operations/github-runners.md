# GitHub runners: GitHub-hosted and self-hosted (for `arima`)

This document covers runner options and a practical self-hosted setup for the `arima` repository.

## Runner options

### GitHub-hosted runners (recommended default)
Use for normal CI whenever possible.

Pros:
- clean/ephemeral environment per job
- managed by GitHub (updates, isolation)
- lower operational and security burden

Cons:
- less control over hardware/network
- limited customization persistence

Arima's active workflows use GitHub-hosted runners by default.

### Self-hosted runners (advanced / controlled environments)
Use when you need:
- special hardware (GPU, ARM, high-memory)
- private network access to internal systems
- preinstalled toolchains/caches
- custom OS images

Tradeoff: you own security, patching, and maintenance.

## Labels and targeting

The example workflow and setup script use these labels:

- `self-hosted`
- `linux`
- `x64`
- `arima`

Target them in a workflow:

```yaml
runs-on: [self-hosted, linux, x64, arima]
```

Use specific labels to avoid accidentally routing jobs to the wrong machine.

## Self-hosted runner setup (Linux/macOS)

Scripts provided:
- `scripts/setup-self-hosted-runner.sh`
- `scripts/remove-self-hosted-runner.sh`

After registration, run the manual workflow
`.github/workflows/self-hosted-runner-validation.yml` with the
`self-hosted,linux,x64,arima` labels to verify the runner before scheduling other
work onto it.

### 1) Get a registration token
In GitHub: `Repository Settings -> Actions -> Runners -> New self-hosted runner`.
The token is short-lived.

### 2) Configure and start the runner

```bash
cd /path/to/arima
RUNNER_URL=https://github.com/<owner>/arima \
RUNNER_TOKEN=<short-lived-registration-token> \
RUNNER_LABELS=self-hosted,linux,x64,arima \
./scripts/setup-self-hosted-runner.sh
```

Optional service install (Linux systemd):

```bash
RUNNER_URL=https://github.com/<owner>/arima \
RUNNER_TOKEN=<short-lived-registration-token> \
INSTALL_SERVICE=1 \
RUN_AS_USER=actions-runner \
./scripts/setup-self-hosted-runner.sh
```

The setup script requires HTTPS for `RUNNER_URL`, validates the release version,
and verifies the downloaded tarball against a pinned sha256 before extraction.
For a version other than the default, supply `RUNNER_SHA256` from the
`actions/runner` release asset digest:

```bash
RUNNER_VERSION=<x.y.z> RUNNER_SHA256=<64-hex-digest> ... ./scripts/setup-self-hosted-runner.sh
```

### 3) Remove the runner

```bash
RUNNER_TOKEN=<short-lived-removal-token> \
./scripts/remove-self-hosted-runner.sh
```

## Docker-based actions on self-hosted runners

Docker-based steps on a self-hosted runner require:

- Docker Engine installed and running
- runner user has permission to access the Docker daemon (typically `docker` group)
- network access to pull images (or pre-pulled images)

Example Docker-based action step:

```yaml
- uses: docker://rust:1.82-bookworm
  with:
    args: bash -lc "cargo --version && cargo build --locked"
```

Example Docker CLI step:

```yaml
- run: docker run --rm -v "$PWD":/work -w /work rust:1.82-bookworm cargo --version
```

## Security guidance for self-hosted runners (important)

Self-hosted runners can execute arbitrary code from workflows. Treat them as sensitive infrastructure.

### Do
- Use self-hosted runners for **private/trusted repositories only**.
- Disable or restrict self-hosted runner use for public repos/forks.
- Require branch protection and code review before running privileged workflows.
- Use **ephemeral runners** for less-trusted workloads (`EPHEMERAL=1`).
- Run as a dedicated low-privilege user (never root).
- Use GitHub Environments with required reviewers for production/secrets.
- Limit secrets to only the jobs that need them.
- Pin third-party actions to full commit SHAs and keep runner/OS patched.
- Isolate runners (VM/container/host hardening), restrict network egress, and monitor logs.
- Clean workspace/state between jobs (ephemeral runners do this by design).

### Don't
- Do not run untrusted `pull_request` code from forks on persistent self-hosted runners.
- Do not expose broad cloud credentials or long-lived tokens to all workflows.
- Do not mount the Docker socket into untrusted containers unless you fully understand the risk (socket access is effectively host control).
- Do not reuse runners across trust boundaries without strong isolation.

## Recommended policy for `arima`

- Default CI: GitHub-hosted runners.
- Self-hosted runners: only for trusted internal workflows, with labels `self-hosted,linux,x64,arima`.
- Sensitive jobs (publish/deploy): GitHub Environment + reviewers + minimal secrets.
- Add a dedicated runner group/policy at org level if `arima` is in an organization.

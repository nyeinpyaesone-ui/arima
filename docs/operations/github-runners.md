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

The setup script derives OS/arch labels from the host and adds the custom `arima` label:

- `self-hosted`
- `linux` or `macos`
- `x64` or `arm64`
- `arima`

On an aarch64 Linux host the derived set is `self-hosted,linux,arm64,arima`. Target the matching set:

```yaml
runs-on: [self-hosted, linux, arm64, arima]
```

For x64 Linux use `[self-hosted, linux, x64, arima]`. Set `RUNNER_LABELS` explicitly only when you need extra routing labels; the script warns if the explicit set omits the derived OS/arch label.

## Self-hosted runner setup (Linux/macOS)

Scripts provided:
- `scripts/setup-self-hosted-runner.sh`
- `scripts/remove-self-hosted-runner.sh`

After registration, run the manual workflow
`.github/workflows/self-hosted-runner-validation.yml` and choose the matching
`runner-arch` (`arm64` or `x64`) to verify the runner before scheduling other
work onto it.

### 1) Get a registration token
In GitHub: `Repository Settings -> Actions -> Runners -> New self-hosted runner`.
The token is short-lived.

### 2) Configure and start the runner

```bash
cd /path/to/arima
RUNNER_URL=https://github.com/<owner>/arima \
RUNNER_TOKEN=<short-lived-registration-token> \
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
- uses: docker://public.ecr.aws/docker/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85
  with:
    args: bash -lc "cargo --version && cargo build --locked"
```

Example Docker CLI step:

```yaml
- run: docker run --rm -v "$PWD":/work -w /work public.ecr.aws/docker/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 cargo --version
```

## Security guidance for self-hosted runners (important)

Self-hosted runners can execute arbitrary code from workflows. Treat them as sensitive infrastructure.

**Repository visibility:** `arima` is a **public** repository. GitHub recommends
self-hosted runners almost exclusively for private/trusted repositories because
persistent runners can be compromised by untrusted code. This repository's
hybrid lane mitigates that by running on the self-hosted runner only for trusted
`push`, tag `workflow_call`, or `workflow_dispatch` runs from `main`/`arima` —
never PR or merge-group events. Still, host that runner on an isolated,
ephemeral/low-privilege machine (prefer `EPHEMERAL=1` or JIT runners), protect
`main`/`arima`, and treat the host as trusted infrastructure.

### Do
- Prefer self-hosted runners for **private/trusted repositories**; for public repos restrict them to trusted refs/events only and isolate the host.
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
- Self-hosted runners: only for trusted internal workflows (`push`/`workflow_call`, or manual dispatch from `main`/`arima`; never `pull_request`/`merge_group`), with labels derived for the host: `self-hosted,linux,x64,arima` or `self-hosted,linux,arm64,arima` (Darwin uses `macos`). Isolate the host and prefer ephemeral/JIT registration because the repository is public.
- `hybrid-runtime-qualification.yml` runs native Rust/DB/outbox/API-smoke qualification on the trusted self-hosted `linux,arm64,arima` lane after hosted checks pass; PRs and merge groups stay hosted-only.
- Sensitive jobs (publish/deploy): GitHub Environment + reviewers + minimal secrets.
- Add a dedicated runner group/policy at org level if `arima` is in an organization.

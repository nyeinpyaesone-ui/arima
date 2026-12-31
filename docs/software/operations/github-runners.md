# GitHub-hosted runners for `arima`

All ARIMA CI/CD runs on GitHub-hosted runners. Workflows use explicit
GitHub-hosted labels and must not depend on host-local toolchains, caches,
Docker images, or persistent services.

## Runner labels and job model

- Every job uses `runs-on: ubuntu-24.04` (x64 Linux).
- PostgreSQL and Redis are provided by GitHub Actions service containers with
  digest-pinned images; they are discarded with the runner after each job.
- Each job starts in a fresh GitHub-managed VM, so workspace state is ephemeral
  by design.
- Do not add custom runner labels, runner registration scripts, or persistent
  host services.

## Tools and caches

GitHub-hosted Ubuntu runners provide Docker Engine with Compose, `psql`,
`pg_isready`, Python, `git`, `curl`, `sha256sum`, and `shellcheck`. Workflows
still install pinned tool versions where reproducibility depends on them:

- `scripts/ci/install-rust-toolchain.sh` installs the exact toolchain from
  `rust-toolchain.toml` and bootstraps a checksum-pinned `rustup-init` if
  `rustup` is absent.
- Rust toolchain (`~/.rustup`), Cargo registry/git data, and `rust-api/target`
  are cached with GitHub-owned `actions/cache` keyed by runner OS/architecture
  and `rust-api/Cargo.toml`, `rust-api/Cargo.lock`, and `rust-toolchain.toml`.
- Downloaded pinned tool archives (Trivy, actionlint) are cached
  with `actions/cache`; restored archives are checksum-verified again before
  extraction.
- `actions/setup-python` caches pip downloads; Docker Buildx uses
  `type=gha` cache scopes; `cargo-deny` and `clippy-sarif`/`sarif-fmt` binaries
  use `actions/cache`; `security-scans.yml` verifies and extracts a
  checksum-pinned `cargo-audit` release archive each run.
- Never cache Trivy's vulnerability database (`~/.cache/trivy`) so every scan
  downloads current advisories.

`scripts/ci/install-rust-toolchain.sh` and the tool installers are
checksum-verified and must remain self-contained; do not read from a developer
machine or a shared host cache.

## Docker-based steps

Docker-based actions and CLI steps run natively on GitHub-hosted runners. Keep
required Docker images digest-pinned, and keep service container images
digest-pinned as well. Buildx cache scopes are centralized in
`reusable-container-publish.yml`.

## Security and supply chain

- GitHub-hosted runners are isolated and recreated per job; do not add
  persistent hosts or broad cloud credentials.
- Pin third-party actions to full commit SHAs and pin container images by tag
  and digest.
- Keep top-level `permissions: contents: read`; elevate only in the job that
  needs `packages: write` or staging deployment secrets.
- Never use `pull_request_target` or interpolate untrusted `${{ }}`
  expressions directly inside `run:`; hoist values into `env:`.
- Staging deployment credentials remain limited to the `staging` environment
  on `main` deployments.
- Lint workflow changes with the pinned `actionlint` step in
  `arima-core-qualification.yml`.

## Validation

Push a branch or open a pull request to run the GitHub-hosted core
qualification jobs (`Rust compile and release build` and
`Rust and PostgreSQL qualification`). A manual runner-validation workflow is
unnecessary because GitHub manages runner lifecycle and host images. Trusted
non-PR qualification is gated by `trusted-gate` after both required hosted jobs
succeed; tag-driven release tags then publish through
`reusable-container-publish.yml`, while `main` pushes do not publish or
auto-deploy.

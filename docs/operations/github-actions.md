# GitHub Actions setup for `arima`

This page documents a generic set of GitHub Actions templates originally written for a root `workspace_app` crate, with `arima` used as the assumed repository name. It is reference material, not a description of arima's active CI.

> **Reference only.** The workflow files described here are kept under
> `workflow-examples/` and are **not** active in `.github/workflows/`. They are
> generic templates for a root `workspace_app` crate, whereas `arima` builds
> from `rust-api/Cargo.toml` and already has its own qualified workflows in
> `.github/workflows/`. They also use floating action tags and broad
> permissions that do not meet this repository's workflow-hygiene rules. Do not
> copy them into `.github/workflows/` without adapting the paths, pinning
> third-party actions to commit SHAs, and tightening permissions.

## Workflows

### 1) `ci.yml` (primary CI)
Runs on pushes/PRs and manual dispatch.

- Checks out code (`actions/checkout@v4`)
- Installs stable Rust (`dtolnay/rust-toolchain@stable`) with `rustfmt` and `clippy`
- Caches Cargo/target artifacts (`Swatinem/rust-cache@v2`)
- Runs:
  - `cargo fmt --all -- --check`
  - `cargo clippy --all-targets --all-features --locked -- -D warnings`
  - `cargo test --all-features --locked`
  - `cargo build --release --locked`
- Uploads the built binary as a workflow artifact

Security/ops features:
- least-privilege `permissions: contents: read`
- `concurrency` to cancel superseded runs on the same ref
- explicit timeout

### 2) `reusable-rust-ci.yml` (reusable workflow)
A `workflow_call` reusable workflow that can be consumed by other workflows in this repo or by other repos (when made accessible).

Inputs:
- `rust-toolchain` (default `stable`)
- `run-tests` (default `true`)
- `upload-artifact` (default `false`)
- `artifact-name`

Secrets:
- optional `CARGO_REGISTRY_TOKEN` (for downstream publish flows)

Once the reusable file is promoted into `.github/workflows/`, call it from another workflow with a root-relative path. GitHub only resolves local reusable workflows from that directory; a path under `docs/` is not valid:

```yaml
jobs:
  ci:
    uses: ./.github/workflows/reusable-rust-ci.yml
    with:
      rust-toolchain: stable
      run-tests: true
```

### 3) `advanced-ci.yml` (matrix + reusable)
Demonstrates advanced patterns:
- calls the reusable workflow for a fast/stable Linux gate
- matrix across OSes (`ubuntu`, `macos`, `windows`)
- toolchain matrix/include examples (`stable`, MSRV example `1.75.0`, `nightly`)
- `fail-fast: false` and `continue-on-error` for experimental nightly
- per-matrix artifact naming (`arima-<os>-<toolchain>-<sha>`)

Adjust the MSRV (`1.75.0`) to the project's actual minimum supported Rust version.

### 4) `security.yml` (audit/scanning)
Runs on PRs, pushes, schedule, and manual dispatch.

- `cargo audit` for RustSec advisories
- `cargo deny check` for advisories/licenses/bans/sources (uses `deny.toml`)
- GitHub Dependency Review action on pull requests
- CodeQL analysis job (Rust) for code scanning

Notes:
- CodeQL Rust support/availability can vary by GitHub plan/org configuration. If it fails in your environment, disable that job or use a supported configuration.
- `dependency-review-action` only runs on `pull_request` events.

### 5) `release.yml` (tagged releases + artifacts)
Triggers on version tags like `v1.2.3` (and manual dispatch).

- builds release binaries on a target matrix (Linux/macOS/Windows)
- packages artifacts with OS-appropriate archives
- uploads build artifacts
- creates a GitHub Release and attaches assets
- includes an optional manual `cargo publish --dry-run` job gated by workflow input and the `crates-io` environment

Before enabling real publishing:
- create a `crates-io` environment in GitHub
- add `CARGO_REGISTRY_TOKEN` as an environment secret
- add required reviewers for the environment (recommended)
- remove `--dry-run` in the publish step when ready

### 6) `self-hosted-runner-example.yml`
Manual workflow showing how to target self-hosted runners with labels:

```yaml
runs-on: [self-hosted, linux, x64, arima]
```

It also demonstrates:
- running normal build steps on a self-hosted runner
- using a Docker-based GitHub Action (`docker://rust:...`)
- using the local Docker CLI on the runner

## Required GitHub repository settings (recommended)

- Protect `main`/`master` branch and require CI checks to pass.
- Enable Dependabot alerts and security updates.
- Enable code scanning (CodeQL) if available.
- Use GitHub Environments for sensitive secrets (e.g. crates.io publishing).
- Restrict workflow token permissions at org/repo level where possible.

## Secrets and environments

This repo's workflows are designed to work without secrets for CI. Optional secrets:

- `CARGO_REGISTRY_TOKEN` (environment secret in `crates-io`) for publishing releases

Best practices:
- prefer environment secrets over repository-wide secrets for sensitive operations
- never print secrets in logs
- use least-privilege `permissions` per workflow/job
- avoid passing secrets to untrusted fork PR workflows

## Local equivalent checks

The commands above are the template's root-crate equivalents. In `arima`, run the crate-scoped commands from `AGENTS.md` instead:

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
```

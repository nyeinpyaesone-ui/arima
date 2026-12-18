# GitHub Actions reference for `arima`

Arima's active CI lives in `.github/workflows/` — primarily
`arima-core-qualification.yml` plus its trusted-lane reusable workflow
`hybrid-runtime-qualification.yml`, then release, container-publish,
PHP-client, Supabase qualification, `dependency-security.yml` and
`self-hosted-runner-validation.yml` workflows. `AGENTS.md` owns the required job
names, trigger matrix and workflow-hygiene rules. This page records reusable
patterns; it is not a second workflow catalog.

## Patterns

### Primary checks

- Checkout and install the pinned toolchain from `rust-toolchain.toml`.
- Run fmt/clippy/test/build with `--locked` against `rust-api/Cargo.toml`.
- Set `permissions: contents: read` at workflow level and elevate only where a job needs it.
- Use `concurrency` to cancel superseded PR/merge-group runs on the same ref, keep `cancel-in-progress: false` on trusted push/publish/deploy paths, and set explicit job timeouts.
- Cache the Rust toolchain (`~/.rustup`), Cargo registry/git data and build artifacts with GitHub-owned `actions/cache` (keyed by runner OS/architecture and `rust-api/Cargo.toml`, `rust-api/Cargo.lock`, `rust-toolchain.toml`). Cache downloaded pinned tool archives (Trivy, actionlint, Supabase CLI) with `actions/cache` too, and re-verify their pinned sha256 after restore before extracting. This repository's Actions policy rejects non-allowlisted third-party actions such as `Swatinem/rust-cache`; keep security-tool binary caches on the same `actions/cache` pin. Never cache Trivy's vulnerability database (`~/.cache/trivy`): each scan must download current advisories.

### Reusable workflows

A `workflow_call` workflow can accept typed inputs and optional secrets. Local
calls must use a path directly under `.github/workflows/`; subdirectories and
paths under `docs/` are not valid:

```yaml
jobs:
  ci:
    uses: ./.github/workflows/reusable-workflow.yml
    with:
      rust-toolchain: stable
      run-tests: true
```

### Matrix builds

Use `strategy.matrix` with `fail-fast: false`, an `include` entry for variants,
and `continue-on-error` only for explicitly experimental combinations. Keep
artifact names unique per OS/toolchain/SHA.

### Security jobs

`dependency-security.yml` runs pinned `cargo-audit` against `rust-api/Cargo.lock`
and `cargo-deny check advisories` against `rust-api/Cargo.toml` on dependency
changes, weekly, and manual dispatch. Pull requests also run GitHub Dependency
Review. Core qualification scans the locally built Python API, Rust API and
outbox worker images with checksum-pinned Trivy (`scripts/ci/install-trivy.sh`
and `scripts/ci/scan-container-images.sh`), and `reusable-container-publish.yml`
builds candidate images locally and scans them before pushing any tag; it
exposes both hyphenated (`api-digest`, `worker-digest`) and underscore
(`api_digest`, `worker_digest`) output aliases for caller compatibility, and the
staging deploy job scans the exact digests again before applying. The hybrid
lane compares the migrated database revision against the single `alembic heads`
value rather than a hardcoded revision. A fixable
critical vulnerability fails the job and blocks publish/deploy (unfixed base
advisories are ignored so pinned base images with `will_not_fix` entries do not
block the pipeline forever). CodeQL is not enabled. Pin
third-party actions to full commit SHAs and hoist `${{ }}` expressions out of
`run:` into `env:`; grant `security-events: write` only if a CodeQL job is added
later.

### Release and publishing

Tag-triggered builds should produce an immutable artifact and attach it to a
GitHub Release; keep deployment secrets behind an environment with reviewers.
Arima's release flow calls the core qualification workflow via `workflow_call`;
publishing is centralized in `reusable-container-publish.yml`, and GitHub
Release creation waits for `docker-publish` to finish scanning and publishing.
Do not add a second release path. Release `workflow_dispatch` runs on the
validated tag ref still pass through the self-hosted hybrid lane and
`trusted-gate`. Trusted `main` pushes publish `sha-<commit>`/`main` images and
then auto-deploy the publisher's exact digests to staging through
`kubernetes-staging-manifest-validation.yml` (`environment: staging`,
`confirm=arima-staging`, prod-context refusal, digest pinning, pre-apply scan
and captured-revision rollback); manual dispatch remains the fallback and
resolves then scans the tag digest before applying. Called reusable workflows do
not receive caller secrets implicitly, so the staging deploy caller passes
`KUBE_CONFIG_STAGING` explicitly and the called workflow declares it as a
required `workflow_call` secret.

### Self-hosted runners

Target them with explicit labels and only for trusted workflows:

```yaml
runs-on: [self-hosted, linux, arm64, arima] # host-derived arch label; or x64
runs-on: [self-hosted, linux, arima]        # any Linux arima host (hybrid lane)
```

`self-hosted-runner-validation.yml` is manual-only and uses a `runner-arch`
choice (`arm64`/`x64`); it targets `linux, arima`, asserts the selected arch
against `runner.arch` (failing fast instead of queueing forever), verifies
Docker/psql/Python prerequisites, and validates toolchain, locked Cargo
metadata, fmt, clippy, release builds, OpenAPI coverage and runner-script
syntax. `hybrid-runtime-qualification.yml` is `workflow_call`-only, targets
`linux, arima` so a single host architecture cannot starve the lane, and runs
the trusted self-hosted native Rust/DB/outbox/API-smoke qualification for
non-PR events; manual dispatch reaches it only from `main`/`arima` or a release
tag ref. The self-hosted steps do not rely on host-local tool caches: caches are
restored and saved through GitHub's Actions cache service via the same pinned
`actions/cache`, and `scripts/ci/install-rust-toolchain.sh` bootstraps a
checksum-pinned `rustup-init` when `rustup` is absent. Because this repository
is public, run the self-hosted lane on an isolated/ephemeral low-privilege
runner, register ephemerally by default, and never route PR or merge-group
events to it. See `github-runners.md` for setup and security guidance.

## Repository settings

- Protect `main` and require the qualification checks named in `AGENTS.md`.
- Keep workflow permissions least-privilege; no `pull_request_target`.
- Use GitHub Environments with reviewers for publishing or deployment secrets.
- Re-check ruleset enforcement via the GitHub API before relying on a merge gate.

## Local equivalent checks

```bash
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api
cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker
```

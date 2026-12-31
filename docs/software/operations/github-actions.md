# GitHub Actions reference for `arima`

Arima's active CI lives in `.github/workflows/` — primarily
`arima-core-qualification.yml`, then `ci.yml` (fast repository contract gates:
OpenAPI structure and route coverage, release metadata, Alembic single-head,
and container promotion test), release, container-publish,
PHP-client, `redis-qualification.yml`, plus `dependency-security.yml`
and `security-scans.yml`. The template SARIF workflow (`rust-clippy.yml`,
weekly/manual only and upload-only; push/PR Clippy runs as a blocking gate in
core qualification) is not a qualification gate; `hadolint.yml` was removed; `secret-scan.yml` is the
checksum-pinned full-history gitleaks scan (server-side secret enforcement).
The ship-pipeline scaffold requires `.github/workflows/ci.yml` to exist at phase 0;
it complements, never replaces, qualification and secret scan.
Workflow-hygiene rules are defined in `docs/agents/ENGINEERING-PLAYBOOK.md` (§13 CI/CD). This page records reusable patterns; it is not a second workflow catalog.

## Patterns

### Primary checks

- Checkout and install the pinned toolchain from `rust-toolchain.toml`.
- Run fmt/clippy/test/build with `--locked` against `rust-api/Cargo.toml`.
- Set `permissions: contents: read` at workflow level and elevate only where a job needs it.
- Cache the Rust toolchain (`~/.rustup`), Cargo registry/git data and build artifacts with GitHub-owned `actions/cache` (keyed by runner OS/architecture and `rust-api/Cargo.toml`, `rust-api/Cargo.lock`, `rust-toolchain.toml`). Cache downloaded pinned tool archives (Trivy, actionlint) with `actions/cache` too, and re-verify their pinned sha256 after restore before extracting. This repository's Actions policy rejects non-allowlisted third-party actions such as `Swatinem/rust-cache`; keep security-tool binary caches on the same `actions/cache` pin. Never cache Trivy's vulnerability database (`~/.cache/trivy`): each scan must download current advisories.

### Triggers, conditions, and concurrency

- Automatic triggers in use: `push` to `main` and `v*.*.*` tags, `pull_request` to `main` (many workflows `paths`-filtered), `merge_group` (`checks_requested`), and weekly `schedule` (`dependency-security.yml`, `security-scans.yml`, `rust-clippy.yml`), plus `workflow_dispatch` / `workflow_call` for manual and reusable runs. PR triggers target `main` only; never use `pull_request_target`. Set explicit job timeouts.
- Guard jobs and steps with `if` (expression without `${{ }}`); use `needs.*.result`, `always()`, and `failure() || cancelled()` for cleanup. `workflow_call` callees inherit the caller's `github.event_name` and `github.workflow`, so gate called jobs on `inputs.*` (see `deploy-staging` in `kubernetes-staging-manifest-validation.yml`). `trusted-gate` in `arima-core-qualification.yml` fails closed on non-PR trusted refs unless both upstream `needs.*.result` are `success`.
- For PR-triggered workflows, scope `concurrency.group` with `github.event.pull_request.head.repo.full_name || github.repository` and the PR head ref/`github.ref` to isolate forks; called workflows use a literal group prefix so they cannot cancel their caller. Only one run/job per group runs at a time (others queue or cancel). Set `cancel-in-progress: true` only for supersedable PR/merge-group runs; keep `false` on main push, publish, and deploy paths (`dockerhub-publish.yml`, `dependency-security.yml`, `deploy-arima-staging` job).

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

`security-scans.yml` runs pinned `cargo-audit` against `rust-api/Cargo.lock`
(including its documented advisory exception) and the HIGH/CRITICAL Trivy
container scan on image-relevant changes, weekly, and manual dispatch.
`dependency-security.yml` runs `cargo-deny check advisories` against
`rust-api/Cargo.toml` on dependency changes, weekly, and manual dispatch; pull
requests also run GitHub Dependency Review. Core qualification scans the locally
built Python API, Rust API, outbox worker and frontend images with checksum-pinned Trivy
(`scripts/ci/install-trivy.sh` and `scripts/ci/scan-container-images.sh`) and
uploads CycloneDX SBOM artifacts for those images, and `reusable-container-publish.yml`
builds candidate images locally and scans them before pushing any tag; it
exposes both hyphenated (`api-digest`, `worker-digest`) and underscore
(`api_digest`, `worker_digest`) output aliases for caller compatibility, and the
staging deploy job scans the exact digests again before applying. Core
qualification compares the migrated database revision against the single
`alembic heads` value rather than a hardcoded revision. A fixable
critical vulnerability fails the job and blocks publish/deploy (unfixed base
advisories are ignored so pinned base images with `will_not_fix` entries do not
block the pipeline forever). `secret-scan.yml` installs checksum-pinned gitleaks
v8.30.1 and scans the full fetched git history (`gitleaks git --redact --verbose
--exit-code 1`) on `main` pushes, pull requests and manual dispatch; the local
pre-commit hook remains convenience only and must not be treated as the
enforcement point. CodeQL is not enabled. Pin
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
validated tag ref still pass through hosted qualification and `trusted-gate`.
`main` pushes do not auto-deploy; the only `main`-triggered publishing is the
Docker Hub dev channel (`dockerhub-publish.yml`). Tag-driven `release.yml` calls
`reusable-container-publish.yml`, which scans locally built candidates,
pushes the immutable version tag with SBOM/provenance attestations, and verifies
and reports registry digests. Staging deployment is a manual dispatch of
`kubernetes-staging-manifest-validation.yml` on `main` (`deploy=true`,
`confirm=arima-staging`, `image-tag=<published tag>`) or a `workflow_call`
caller on `main` (`auto-deploy=true`, `confirm=arima-staging`, `api-digest`,
`worker-digest`; `environment: staging`, prod-context refusal, digest pinning,
pre-apply scan and captured-revision rollback); deployment requests outside
`main` fail closed instead of being skipped. Manual dispatch resolves the
supplied published tag to digests and scans them before applying.
Called reusable workflows do not receive caller secrets implicitly, so the
staging deploy caller passes `KUBE_CONFIG_STAGING` explicitly and the called
workflow declares it as a required `workflow_call` secret.

Docker Hub publishing (`dockerhub-publish.yml`, workflow name `Docker Hub
Publish`) needs the `DOCKER_USER` and `DOCKER_PASSWORD` repository secrets;
both are validated before any build work and the registry login runs before
candidate image builds, so missing or mismatched credentials (for example an
account password on a 2FA account that requires an access token) fail fast
with an explicit error; never pass `-p` on `docker login` — pipe the password
via `--password-stdin`.
It publishes Docker Hub dev tags on `main` pushes (`:<short-sha>`, `:latest`)
and version tags on dispatch with an existing tag, via
`reusable-container-publish-dockerhub.yml`; release-tag version publishes are
owned by `release.yml`'s `dockerhub-publish` job so the tag is built once. As a publish path it keeps
`cancel-in-progress: false`. The GHCR release path (`release.yml` →
`reusable-container-publish.yml`) remains the only release path.

### GitHub-hosted runners

All jobs target GitHub-hosted runners with explicit labels (`ubuntu-24.04`):

```yaml
runs-on: ubuntu-24.04
```

Jobs that need PostgreSQL or Redis use GitHub Actions service containers with
digest-pinned images. On GitHub-hosted runners, Docker Engine, Compose, `psql`,
`pg_isready`, Python, `git`, `curl`, `sha256sum`, and `shellcheck` are
available without host setup. Caches are restored and saved through GitHub's
Actions cache service via pinned `actions/cache`; tool archives are
checksum-verified again after restore, and `scripts/ci/install-rust-toolchain.sh`
bootstraps a checksum-pinned `rustup-init` when `rustup` is absent. The
repository uses no persistent runner host or local cache dependency. See
`github-runners.md` for runner and security details.

## Repository settings

- Protect `main` and require the qualification checks named in this page.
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

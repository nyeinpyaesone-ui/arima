# Delivery pipeline — end-to-end procedure

Systematic step-by-step index from local development to production for the
`arima` platform. Each step points at the doc or workflow that owns its rules;
this page does not restate them (`github-actions.md` is the pattern catalog,
not a second workflow catalog). Verified against the tree at the phase-7 ship
state; update the pointers, not the rules, when ownership moves.

## 1. Local development (pre-build)

- **Devcontainer (preferred):** `.devcontainer/devcontainer.json` — bootstraps
  via `scripts/dev-env-setup.sh --generate-env-only`, brings up the Compose
  stack (API, nginx, PostgreSQL; Redis and outbox-worker are opt-in Compose
  profiles), forwards ports 8000/8080/5432, and
  sets `ARIMA_REQUIRE_DB_TESTS=1` so DB tests run instead of skipping.
- **Manual:** `scripts/dev-env-setup.sh` (env generation + stack),
  `scripts/arima-rust.sh` (runner commands; Docker/Podman auto-detection via
  `ARIMA_CONTAINER_RUNTIME`).
- Contracts: env variables — `environment-variables.md`; local stack/ports/
  volumes — `docs/agents/local-runtime.md`; DB roles — `scripts/db/bootstrap-roles.sql`.
- Migrations run locally only via Alembic. CI and bootstrap never run remote
  migrations (`docs/agents/CODING-STANDARDS.md`).
- Local equivalent checks: `github-actions.md` §Local equivalent checks.

## 2. Push / pull request — qualification gates

- `arima-core-qualification.yml` — pinned toolchain, `--locked`
  fmt/clippy/test/build, ephemeral digest-pinned PostgreSQL/Redis service
  containers, inline single-`alembic heads` vs `alembic_version` comparison
  (`release.yml` resolves the head via `scripts/ci/resolve-alembic-head.py`),
  Trivy scans of locally built images (`scripts/ci/install-trivy.sh`,
  `scripts/ci/scan-container-images.sh`) and CycloneDX SBOM artifacts for the
  four images (Python API, Rust API, outbox worker, frontend).
- Fast contract gates: `ci.yml` runs release-metadata consistency, Alembic
  single-head, container-promotion-gate regression, OpenAPI structure and
  route-coverage checks on every push/PR to `main`; it complements, never
  replaces, full qualification.
- Parallel gates: `dependency-security.yml` (dependency changes, weekly,
  manual), `secret-scan.yml` (checksum-pinned gitleaks, full history),
  `security-scans.yml` (Rust API, outbox worker and frontend images),
  `redis-qualification.yml`, `php-integration.yml`.
- `rust-clippy.yml` is an advisory SARIF template, not a qualification
  gate (`github-actions.md`); `hadolint.yml` was removed.
- `main` protection requires the checks named in `github-actions.md`
  §Repository settings; re-verify ruleset enforcement via the GitHub API
  before relying on a merge gate.
- Concurrency policy: cancel superseded PR/merge-group runs; keep
  `cancel-in-progress: false` on trusted push/publish/deploy paths.

## 3. Release (tag-driven, GHCR is the only release path)

1. Push tag `v*.*.*` → `release.yml`.
2. Release calls `arima-core-qualification.yml` via `workflow_call`
   (hosted qualification + `trusted-gate`; dispatch runs on the validated tag
   ref pass through the same path).
3. `reusable-container-publish.yml` builds candidate images, scans them with
   Trivy **before** any tag is pushed, pushes immutable version tags with
   SBOM/provenance attestations, and reports registry digests (outputs
   `api-digest`/`worker-digest` plus underscore aliases).
4. GitHub Release creation waits for `docker-publish` and `dockerhub-publish`
   to finish.
5. Docker Hub channel: `release.yml`'s `dockerhub-publish` job publishes
   `:<version>` on release tags; `dockerhub-publish.yml` (name `Docker Hub
   Publish`) publishes `:<short-sha>` + `:latest` dev tags on `main` pushes and
   `:<version>` on dispatch with an existing tag. Both delegate to
   `reusable-container-publish-dockerhub.yml`. Requires `DOCKER_USER` /
   `DOCKER_PASSWORD` secrets; never `-p` on `docker login`.
6. Do not add a second release path (`github-actions.md` §Release and
   publishing).

## 4. Staging deployment (Kubernetes, ADR-011/ADR-014)

- **Manual:** `workflow_dispatch` of
  `kubernetes-staging-manifest-validation.yml` on `main` with `deploy=true`,
  `confirm=arima-staging`, `image-tag=<published tag>`; the tag is resolved to
  digests and re-scanned before apply.
- **Release-chained (contract declared; no caller wired yet):** the workflow
  accepts a `workflow_call` caller with `auto-deploy=true`,
  `confirm=arima-staging`, `api-digest`, `worker-digest`; it runs in
  `environment: staging`, digest-pins, pre-scans, and rolls back to the
  captured revision. `release.yml` does not call it today — only manual
  dispatch is wired. Called workflows receive secrets explicitly (e.g.
  `KUBE_CONFIG_STAGING`), never implicitly.
- Requests outside `main` fail closed. Deployment secrets live behind GitHub
  Environments with reviewers.
- Manifests: `k8s/staging/` (api, outbox-worker, worker-config,
  backup-pvc, backup-cronjob, monitoring, network-policy, kustomization).
  Preflight: `scripts/operations/staging-deploy-preflight.py`.
- Rules and gates: `KUBERNETES-STAGING-PLAN.md`.

## 5. Production — gated, not yet wired

- **State:** no production environment or manifests exist. Ship phase 7
  (provision) is blocked on provider checks and owner inputs
  (`.ship/state.yml`, `.ship/progress.md`).
- ADR-011/ADR-014 accept Kubernetes **staging** as the deploy platform;
  production provisioning must complete first. Do not scaffold production
  deploy automation ahead of it (no speculative infrastructure;
  `docs/agents/ENGINEERING-PLAYBOOK.md` §13).
- When provisioned, `production-runbook.md` and `pre-deployment-runbook.md`
  own the production procedure. Open owner/infra items recorded in the
  2026-12-25 health audit reconciliation (`audits/health-2026-12-25.md`):
  scheduled backups + rehearsed restore drill, alert channel/on-call,
  branch protection + first CI gitleaks run.

## Asynchronous wiring between layers

- **Chaining:** `workflow_call` links release → container publish today; the
  staging workflow declares a matching `workflow_call` contract (digests +
  `KUBE_CONFIG_STAGING`) for a future release caller, but no caller is wired
  yet. Each called workflow declares its required secrets and inputs
  explicitly.
- **Digest handoff:** publish outputs are the only deploy inputs; staging
  re-scans the exact digests before applying, and rollback re-points to the
  captured revision — immutable tags make this safe.
- **Fail-closed defaults:** deploys outside `main` fail; preflight validates
  rendered manifests; the migration check compares against the single
  `alembic heads` value; a fixable critical Trivy finding blocks
  publish/deploy.
- **Concurrency:** per-ref groups cancel superseded PR runs but never
  interrupt trusted push/publish/deploy paths.

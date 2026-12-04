# GitHub Actions configuration

## Checked-in delivery workflow

The arima branch contains one dedicated workflow:

- .github/workflows/rust-container-delivery.yml

It provides a narrow Rust container delivery path:

- Pull requests targeting arima and pushes to arima build the Rust API image for linux/amd64 and linux/arm64 with BuildKit. These runs do not publish or deploy.
- GHCR publication is a separate manual job, restricted to workflow_dispatch from refs/heads/arima and packages: write permission.
- Publication requires a committed rust-api/Cargo.lock.
- Kubernetes rollout is optional and manual. It requires both publish and deploy_to_kubernetes inputs, the kubernetes GitHub environment, KUBE_CONFIG_B64, and the required Kubernetes Secrets.
- The deployment applies the image by immutable OCI digest.

## Qualification boundary

This workflow verifies that the Rust container can be built. It is not the core ERP qualification pipeline and does not run the complete Rust test suite, Clippy, rustfmt, Python parity tests, Alembic migration checks, PostgreSQL/RLS integration tests, Dev Container tests, load tests, or recovery tests.

Do not report a commit as production-qualified from a successful container build alone. Restore or add the remaining qualification jobs only as a separately scoped change with explicit test and service contracts.

## Permissions and credentials

- Automatic build jobs have repository contents: read permission only.
- The manual publishing job receives packages: write and uses the job-scoped GITHUB_TOKEN.
- Kubernetes credentials are not stored in Git. KUBE_CONFIG_B64 is required only by the manual deploy job.
- The cluster must already contain arima-runtime and ghcr-pull-secret in the arima namespace.
- GHCR pull credentials should have read:packages only.
- The API runtime receives only the least-privilege RUST_DATABASE_URL. Migration-owner credentials must not be passed to the API.

## Runtime and deployment boundary

- The root Dockerfile and live Render deployment remain on the Python compatibility runtime.
- The Rust Kubernetes manifests are a separate deployment target and do not automatically change Render, production databases, secrets, branch protection or cloud infrastructure.
- PostgreSQL is external and authoritative; no PostgreSQL StatefulSet or automatic migration job is included.
- No worker Deployment is included because the repository does not yet contain a dedicated worker executable.
- Redis is optional infrastructure and is not required for the current API/database path.

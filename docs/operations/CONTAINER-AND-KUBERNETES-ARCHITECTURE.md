# Rust application container and Kubernetes delivery

## Target architecture

~~~text
                         GitHub Actions
                               |
                         BuildKit / buildx
                               |
                    GHCR (OCI image + digest)
                               |
                    Manual, gated rollout
                               |
                         Kubernetes
                               |
                    ClusterIP Service
                               |
                   Rust / Axum API replicas
                               |
                External managed PostgreSQL
                   (authoritative business data)

             Optional worker: not deployed yet
~~~

ARIMA is a Rust modular monolith. The deployable application is the Rust API in the existing rust-api directory. PostgreSQL remains the authoritative source for business and financial state. The database is external to this Kubernetes workload; this repository does not create a PostgreSQL StatefulSet or a second schema migration system.

A worker is not currently part of the deployable runtime. Add a separate worker Deployment only after a worker executable and a concrete asynchronous workload are implemented and qualified. Do not start a second copy of the HTTP API as a worker. Redis is not a prerequisite for this architecture and must not become a source of financial truth.

## Repository implementation

- rust-api/Dockerfile: multi-stage Rust build with BuildKit registry, Git and target-directory caches; the runtime image runs as UID/GID 10001.
- .dockerignore: excludes local environments, credentials, build output and unrelated development files from Docker contexts.
- .github/workflows/rust-container-delivery.yml: multi-platform build, manual GHCR publication and optional manual Kubernetes rollout.
- deploy/kubernetes/base: namespace, service account, ConfigMap, API Deployment, ClusterIP Service and disruption budget.
- Root Dockerfile and render.yaml: remain on the existing Python compatibility runtime. This Rust delivery path does not change the live Render service.

## Delivery behavior

### Pull request and push builds

Pull requests targeting main and pushes to main run a BuildKit build for linux/amd64 and linux/arm64. These runs do not publish to GHCR and do not deploy to Kubernetes.

This workflow is a container-build check only. It does not replace Rust tests, Clippy, formatting, PostgreSQL/RLS integration tests, Python parity tests, migration checks, Dev Container qualification or security review.

### Manual GHCR publication

Run the Rust container delivery workflow manually from the main branch. Set publish to true. The publish job has package-write permission only, tags the image with the branch and commit SHA, emits SBOM/provenance metadata and exposes the resulting OCI digest to the deployment job.

Publication is intentionally blocked until rust-api/Cargo.lock is committed. The this PR branch must be updated with the current main branch Cargo.lock before a build can pass. Generate and review it with:

~~~bash
cargo generate-lockfile --manifest-path rust-api/Cargo.toml
~~~

Commit the resulting lock file only after dependency resolution has been checked. The Dockerfile requires Cargo.lock and always uses --locked; missing lockfiles fail closed.

### Manual Kubernetes rollout

Set both publish and deploy_to_kubernetes to true in the same manual workflow run. The deployment job:

1. Reads KUBE_CONFIG_B64 from the GitHub Actions secret available to the kubernetes environment.
2. Requires the arima-runtime and ghcr-pull-secret Kubernetes Secrets to exist in the arima namespace.
3. Renders the Kustomize base and substitutes the just-published image digest.
4. Applies the manifests and waits for the arima-api Deployment rollout.

The image is deployed by digest, not by a mutable latest tag. No rollout is triggered by a normal push or pull request.

## Cluster prerequisites

Use a managed PostgreSQL service reachable from the cluster. Configure its application connection for the existing least-privilege runtime role: non-superuser, NOBYPASSRLS, and not the owner of protected tables. The connection string must use the provider's required TLS mode. Do not pass migration-owner credentials to the API.

Create the namespace and runtime database Secret:

~~~bash
kubectl apply -f deploy/kubernetes/base/namespace.yaml

kubectl -n arima create secret generic arima-runtime \
  --from-literal=RUST_DATABASE_URL="$RUST_DATABASE_URL" \
  --dry-run=client -o yaml | kubectl apply -f -
~~~

Create a GHCR pull Secret using a credential with read:packages only:

~~~bash
kubectl -n arima create secret docker-registry ghcr-pull-secret \
  --docker-server=ghcr.io \
  --docker-username="$GHCR_USERNAME" \
  --docker-password="$GHCR_READ_TOKEN" \
  --dry-run=client -o yaml | kubectl apply -f -
~~~

Store a base64-encoded kubeconfig as KUBE_CONFIG_B64 in the GitHub Actions kubernetes environment. Restrict that kubeconfig to the arima namespace and only the resources required by this deployment.

Before rollout, set SUPABASE_URL in deploy/kubernetes/base/configmap.yaml to the exact HTTPS Supabase project URL. The API derives the OIDC issuer from that URL and uses the configured audience and tenant claim. A blank or incorrect identity-provider setting causes protected authentication to fail closed; health endpoints do not prove authentication configuration is valid.

The Kubernetes API Deployment receives only RUST_DATABASE_URL and non-secret OIDC configuration. Alembic migrations remain a separate, controlled operation. No migration job, database provisioning, credential rotation or production service mutation is performed by this repository workflow.

## Readiness and runtime controls

- Liveness uses /health/live and is independent of PostgreSQL availability.
- Readiness uses /health/ready and requires a successful PostgreSQL query.
- The API runs as a non-root user with a read-only root filesystem, no Linux capabilities and no service-account token mount.
- Two API replicas and a PodDisruptionBudget are declared; cluster capacity and PostgreSQL connection limits must be validated before production sizing.
- The Service is ClusterIP. Ingress, TLS termination, DNS and network policy remain cluster/environment-specific and are not provisioned here.

## Cutover boundary

The root Python Dockerfile and current Render deployment remain unchanged. The Rust API must pass API parity, OIDC/JWKS, RBAC, tenant RLS, audit, idempotency, accounting, inventory, concurrency, backup/restore and recovery qualification before any production cutover. A successful image build or Kubernetes rollout is not evidence that the Rust migration is complete.

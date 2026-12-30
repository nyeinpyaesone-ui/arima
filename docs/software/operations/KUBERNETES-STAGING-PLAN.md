# ARIMA Kubernetes staging deployment plan

**Decision:** Kubernetes + GHCR is the authoritative staging platform under [ADR-011](../architecture/adr/ADR-011-kubernetes-staging-platform.md). This plan authorizes preparation and isolated staging qualification only. It does not authorize production changes.

## 1. Target topology

```text
Operator / staging test client
          |
          v
   ClusterIP Service
          |
   Rust Axum API (2 replicas)
          |
          +------ dedicated staging PostgreSQL
          |          - Alembic schema history
          |          - arima_runtime (API)
          |          - arima_outbox_worker (worker)
          |          - arima_migrator (migration job only)
          |
          +------ staging OIDC issuer / JWKS

Rust outbox worker (1 replica)
          |
          +------ staging PostgreSQL outbox
          +------ staging webhook receiver (HTTPS)
```

- API image: built from `rust-api/Dockerfile`.
- Worker image: built from `Dockerfile.outbox-worker`.
- Image registry: GHCR; deploy by immutable SHA-256 digest, never by `latest` or a mutable branch tag.
- Database: dedicated staging PostgreSQL, external to the cluster for the first iteration. It must not share the production database or credentials.
- Migration: the existing Alembic lineage remains authoritative. Run migrations as a controlled one-off task using the migration identity; never give migration credentials to the API or worker.
- Network exposure: internal ClusterIP only. Add Ingress/TLS only after the staging hostname, ingress controller and certificate management are selected.
- Pod admission: `arima-staging` enforces, audits and warns on the Kubernetes Pod Security `restricted` profile via namespace labels. Keep workloads compatible with non-root execution, RuntimeDefault seccomp, no privilege escalation and dropped capabilities.
- Network isolation: `k8s/staging/network-policy.yaml` provides default-deny ingress/egress plus checked-in narrow exceptions for cluster DNS (`kube-system/kube-dns` UDP/TCP 53) and Prometheus scrape ingress into the API (`monitoring/prometheus` TCP 10000). Database, OIDC and webhook destination exceptions are still owner-supplied because their staging endpoints are not known; keep them narrow and never use broad `0.0.0.0/0` egress as a substitute.
- Worker: one replica until receiver-side idempotency and multi-worker fencing/recovery have passed staging tests.

## 2. Repository artifacts

- `k8s/staging/namespace.yaml`: isolated namespace.
- `k8s/staging/kustomization.yaml`: staging resource composition and image references.
- `k8s/staging/api.yaml`: API Deployment, ClusterIP Service and PodDisruptionBudget.
- `k8s/staging/outbox-worker.yaml`: separate worker Deployment.
- `k8s/staging/worker-config.yaml`: worker ConfigMap with non-secret outbox tuning.
- `k8s/staging/network-policy.yaml`: default-deny ingress/egress NetworkPolicy plus narrow DNS and monitoring-scrape exceptions; database, OIDC and webhook exceptions remain owner-supplied.
- `k8s/staging/backup-pvc.yaml`: `arima-db-backup` PersistentVolumeClaim backing the backup destination.
- `k8s/staging/backup-cronjob.yaml`: daily `pg_dump` CronJob with a digest-pinned PostgreSQL image that writes to `BACKUP_DESTINATION=/backup` on the backup PVC; owner supplies `arima-api-secrets`, a default StorageClass that binds the PVC, and a live restore drill remains open.
- `k8s/staging/monitoring.yaml`: `arima-monitoring` ConfigMap with Prometheus alert rules (`ArimaApiDown`, `ArimaDatabaseNotReady`, `ArimaServerErrorResponses`, `ArimaDatabasePoolSaturated`) and the internal API `/metrics` scrape job for the staging monitoring stack to consume.
- `scripts/operations/staging-deploy-preflight.py`: fail-closed operator preflight for rendered staging manifests.
- `tests/test_staging_deploy_preflight.py`: regression tests for placeholder, digest, security, probe, CronJob, backup PVC, monitoring and NetworkPolicy rejection.
- `docs/software/architecture/adr/ADR-011-kubernetes-staging-platform.md`: accepted staging decision and boundaries.
- `docs/software/architecture/adr/ADR-014-release-container-staging-policy.md`: container, release and staging hardening policy.

The image digests in the checked-in Kustomize file are deliberately invalid zero-digest placeholders. This makes the manifests non-deployable until an operator replaces both with the exact GHCR image digests produced by the approved build. Do not deploy a mutable tag. Base workloads use mutable `:staging` tags with `imagePullPolicy: Always` as a template only; apply exclusively through the digest-pinned Kustomize/deploy path, never `kubectl apply -f`. The deploy preflight requires a default-deny NetworkPolicy plus the checked-in narrow DNS and monitoring-scrape exceptions, a PVC-backed backup destination, and monitoring alert rules, and rejects empty/wildcard/broad exception rules and ephemeral backup volumes; it must fail against the checked-in template because of the zero-digest placeholders and pass against the operator-rendered manifest once digests are pinned. The deploy workflow additionally validates the live default-deny NetworkPolicy in `arima-staging`; owner-approved narrow database, OIDC and webhook exceptions remain a required input before workloads can reach PostgreSQL, OIDC and the webhook receiver.

## 3. Required staging inputs

These are environment prerequisites, not values to invent or commit:

| Input | Requirement |
|---|---|
| Kubernetes cluster | Dedicated staging cluster or an explicitly isolated staging cluster context; supported Kubernetes version and functioning CNI |
| Namespace | `arima-staging` |
| GHCR | Published API and worker images, pinned by digest; pull access configured if packages are private |
| PostgreSQL | Dedicated staging database on a supported PostgreSQL version; TLS required |
| Database identities | Separate API runtime, outbox worker, Alembic migration and read-only `arima_ai` roles; runtime/worker/AI are non-owner, non-superuser, NOBYPASSRLS |
| OIDC | Staging issuer, JWKS URL, audience, tenant claim and public PKCE client_id (redirect URI `{origin}/app/` registered); staging-only users/tenants |
| Webhook receiver | Staging HTTPS endpoint, receiver verification key/secret and deduplication store |
| Secret delivery | Approved external secret manager or out-of-band Kubernetes Secret creation |
| Observability | Centralized structured logs, metrics collection, alert destination and retention policy |
| Recovery | Staging backup/snapshot policy and tested restore destination |

Do not send cluster credentials, kubeconfig contents, database URLs or secret values into chat or commit them to the repository. Use the organization's secret manager and a namespace-scoped deployment identity.

## 4. Configuration contract

Create Kubernetes Secret `arima-api-secrets` in `arima-staging` with:

- `RUST_DATABASE_URL`: staging PostgreSQL URL using the API runtime role.
- `ARIMA_DB_AI_URL`: staging PostgreSQL URL using the dedicated read-only `arima_ai` role (schema `USAGE` plus column `SELECT` on `suppliers(id, code, name, is_active)` per migration `0036_ai_least_privilege`); never admin, migration or runtime credentials.
- Do not include admin or migration credentials.

Create Kubernetes Secret `arima-outbox-worker-secrets` with:

- `ARIMA_OUTBOX_DATABASE_URL`: staging PostgreSQL URL using the worker role.
- `ARIMA_OUTBOX_WEBHOOK_URL`: staging-only HTTPS receiver URL; no credentials, query string or fragment.
- `ARIMA_OUTBOX_WEBHOOK_SECRET`: at least 32 characters, unique to staging and shared only with the staging receiver.

The API ConfigMap contains non-secret settings: `PORT=10000`, `RUST_LOG=info`, staging `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_JWKS_URL`, `ARIMA_OIDC_AUDIENCE=authenticated`, `ARIMA_OIDC_TENANT_CLAIM=tenant_id`, and the public `ARIMA_OIDC_CLIENT_ID` (checked-in empty so browser Authorization Code + PKCE sign-in buttons stay hidden until the approved public client_id is set; never a client secret). Register the exact redirect URI `{origin}/app/` with the provider for that client. Confirm the issuer matches the staging token's exact `iss`. `ARIMA_BUILD_REVISION` is not checked in: the staging deploy workflow injects it into the temporary API ConfigMap copy as the resolved immutable API image digest, so health and metrics expose a non-secret build revision without a per-release committed value.

API health contract: Kubernetes startup, liveness and readiness probes target `/health/startup`, `/health/live` and `/health/ready` respectively. Liveness and startup do not query PostgreSQL; readiness uses a bounded `SELECT 1`. `/metrics` is an internal Prometheus scrape target reachable only inside the cluster/service network and must never be exposed through a public Ingress or LoadBalancer; alerting and scrape configuration are staging prerequisites.

Worker non-secret settings are bounded: poll interval 1000 ms, batch size 20, lease 60 seconds, max attempts 10, base retry delay 2 seconds, max retry delay 900 seconds, max in-flight 8. Tune only with measured staging results.

Worker health contract: `ARIMA_OUTBOX_HEALTH_PORT=10001`; `/health/live` reports process liveness and `/health/ready` performs a bounded PostgreSQL `SELECT 1` readiness check. Kubernetes startup, liveness and readiness probes target these endpoints. A failed database readiness check removes the worker from readiness without conflating it with process liveness.

The deployment manifests intentionally reference Secrets and ConfigMaps by name; they do not create Secret objects or embed secret values.

## 5. Build, publish and deploy

1. Qualification: a push to protected `main` runs `.github/workflows/arima-core-qualification.yml` on GitHub-hosted runners. The required `Rust compile and release build` and `Rust and PostgreSQL qualification` jobs must succeed; trusted non-PR events also pass `trusted-gate`. Pull-request and merge-group events stay read-only and never publish. `main` pushes do not publish images or deploy staging.
2. Publication: tag-driven `release.yml` qualifies the release tag, then calls `reusable-container-publish.yml` to build both images from the repository root and push the release version:
   - `ghcr.io/nyeinpyaesone-ui/arima/arima-rust-api:<version>`
   - `ghcr.io/nyeinpyaesone-ui/arima/arima-outbox-worker:<version>`
3. The publisher builds both candidate images locally, scans them with checksum-pinned Trivy before pushing any tag, then authenticates with the job-scoped `GITHUB_TOKEN` (`packages: write`), pushes the tags with SBOM/provenance attestations, records the registry-reported digests in the job summary, and verifies each pushed tag resolves to the reported digest. No PAT or pull-request code receives registry credentials.
4. Staging deployment: dispatch `kubernetes-staging-manifest-validation.yml` on `main` with `deploy=true`, `confirm=arima-staging`, and `image-tag=<published tag>`; it resolves that tag to digests and scans those exact digests before applying. A `workflow_call` caller on `main` may instead pass `auto-deploy=true`, `confirm=arima-staging`, the publisher's exact `api-digest`/`worker-digest` inputs, and the explicit `KUBE_CONFIG_STAGING` secret; a deployment request outside `main` fails closed instead of being skipped. The `deploy-staging` job is bound to the `staging` GitHub Environment, whose deployment branch policy is restricted to `main`, and requires:
   - environment secret `KUBE_CONFIG_STAGING`: base64-encoded kubeconfig for a staging-only identity;
   - environment variable `STAGING_KUBE_CONTEXT`: the exact expected context name (case-insensitive refusal of `prod`/`production`);
   - an existing `arima-staging` namespace with at least one NetworkPolicy configured. The job refuses cluster-wide identities and does not create or patch the Namespace object.
5. The deploy job consumes the publisher-provided digests (or resolves the manual-dispatch `image-tag`), re-scans those exact digests, pins them in a temporary copy of `k8s/staging`, and renders the validation manifest including `namespace.yaml`. It combines that render with the live NetworkPolicies read from `arima-staging` (flattening `List`/`NetworkPolicyList` wrappers), runs the full `staging-deploy-preflight.py` on the combined manifest, then strips `namespace.yaml` from a separate temporary apply set and server-side dry-runs and applies only the allowlisted namespaced resources. It records the current deployment revisions, waits for both rollouts, and on failure or cancellation rolls back to the captured prior revisions (or removes first-deployment Deployments) and verifies API liveness. It never applies the zero-digest placeholders in version control and never deploys `latest` or a mutable branch tag. Base manifests carry `imagePullPolicy: Always` and mutable `:staging` tags only as a template; they must never be applied directly with `kubectl apply -f` — always deploy the digest-pinned render through this gated path.
6. The job does not create Secrets/ConfigMaps, run Alembic, or provision PostgreSQL, OIDC or the webhook receiver; complete those out-of-band prerequisites first. Core qualification scans locally built images, the reusable publisher scans candidate images before pushing tags, and the deploy job scans exact digests before applying; all use checksum-pinned Trivy and fail on fixable critical vulnerabilities (unfixed base advisories are ignored). The remaining gates in §7 stay release requirements, and a successful rollout is not ERP acceptance.
7. Production remains excluded: the workflow has no production environment, credential or kube context. `environment: staging` must not be repointed at a production cluster.

## 6. Staging deployment sequence

1. Verify the selected kube context and cluster identity with the platform owner; stop if the context is production.
2. Confirm namespace `arima-staging` is isolated and the deployment identity cannot access production namespaces or secrets.
3. Create/verify the ConfigMap and the two Secrets out-of-band.
4. Provision the staging PostgreSQL database, TLS, roles and grants. Verify the API runtime, worker and read-only AI roles (`arima_ai`) are NOBYPASSRLS, not table owners and not members of the migration role.
5. Take a staging database snapshot. Run the existing Alembic upgrade using a one-off migration job or controlled operator session with `MIGRATION_DATABASE_URL`; verify the expected Alembic head and runtime ACL scripts (`scripts/db/grant-runtime-privileges.sql` and `verify-runtime-security.sql`, with `ARIMA_DB_AI_USER` set for the AI role). Do not run migrations from API startup.
6. Render and validate manifests; inspect image digests, namespaces, Secret references, resource limits and service exposure. The gated deploy job repeats these checks after pinning registry digests. Render the template only to inspect resources; after pinning both digests in a temporary copy and ensuring the live approved default-deny NetworkPolicy (same selectors/policyTypes as `k8s/staging/network-policy.yaml`) and approved narrow database/OIDC/webhook egress exceptions exist in `arima-staging`, run the full deploy preflight on a validation manifest that keeps `namespace.yaml` and combines live NetworkPolicies with the pinned render (§10), and stop on any failure:
   ```bash
   kubectl kustomize "$TEMP_STAGING_DIR" > /tmp/arima-staging-rendered.yaml
   python3 scripts/operations/staging-deploy-preflight.py /tmp/arima-staging-preflight.yaml
   ```
7. Apply the namespaced resources to staging only, through the gated workflow or the reviewed commands in §10. Provision the `arima-staging` namespace separately; the deploy identity is namespace-scoped and the workflow does not create cluster-scoped resources. Strip `namespace.yaml` only from the temporary apply-set kustomization; never apply the zero-digest template directly.
8. Verify rollout, API liveness/readiness, database readiness, auth fail-closed behavior and internal Service connectivity.
9. Run tenant-isolation, RBAC, accounting/inventory invariants, procurement/receiving, sales/fulfillment, POS/payment and treasury workflows against staging fixtures.
10. Verify webhook signature, expiry, replay rejection, idempotent receiver behavior, retry/backoff, lease expiry, dead-letter and worker restart recovery.
11. Run load/soak tests and inspect CPU, memory, database pool saturation, latency, error rates and outbox age.
12. Rehearse database restore and application rollback; capture evidence and sign off staging.

## 7. Qualification gates

| Gate | Pass evidence | Stop condition |
|---|---|---|
| Source | Exact commit SHA, clean review and all required CI checks passed | Stale, skipped, startup-failed or failed required check |
| Images | Both images build, run as UID 10001, scan cleanly, SBOM/provenance recorded and digest pinned | Mutable image reference, critical vulnerability or missing artifact provenance |
| Kubernetes | Server-side dry-run, schema validation, rollout and probe checks pass | Wrong context/namespace, privilege escalation, missing resource limits or failed probes |
| Database | Staging-only endpoint; Alembic lineage and RLS/grants verified | Production endpoint, owner/BYPASSRLS runtime, competing migration history |
| Identity | Staging OIDC issuer/JWKS/audience and tenant mapping verified | Production issuer/credentials or untrusted tenant source |
| ERP integrity | Cross-domain tests, transaction/idempotency/concurrency and audit checks pass | Unbalanced journal, tenant leak, stock invariant violation or duplicate posting |
| Worker | Receiver verifies signature and deduplicates; retries, lease fencing and recovery pass; startup/liveness/readiness probes pass, with `/health/ready` confirming PostgreSQL reachability | Duplicate side effect, unsigned/unverified event, stuck lease, failing health endpoint or unreviewed dead letter |
| Operations | Logs/metrics/alerts, backup restore, rollback and on-call runbook verified | No recovery evidence or no accountable operator |
| Approval | Platform, security and domain/accounting approvers sign exact release record | Any missing approval |

A successful deployment or HTTP 200 is not ERP acceptance.

## 8. Rollback

- API/worker rollback: the deploy job records pre-deploy revision numbers and rolls back to those exact revisions on failure, or deletes first-deployment Deployments; manual recovery redeploys the last known-good immutable image digests and never uses a mutable tag.
- Database rollback: prefer tested forward-fix unless the exact migration has a reviewed downgrade and data-loss analysis. Restore from the staging snapshot only through the approved recovery procedure.
- Worker rollback: stop new delivery, preserve outbox rows and leases, deploy the previous worker digest, then reconcile pending and dead-letter events. Receiver idempotency must prevent duplicate side effects.
- Never roll back by deleting posted journals, stock movements, audit records or outbox evidence.
- Keep production completely outside the staging rollback procedure.

## 9. Production boundary

This plan does not authorize production cluster creation, production database changes, Render/Vercel changes, DNS/TLS changes, traffic shifting, secret rotation, Python removal or Rust production cutover. Those require a separate production ADR/change record, independent security/domain/accounting review, backup/restore evidence and explicit release approval.

## 10. Operator commands (after prerequisites are supplied)

```bash
# Preferred: run the gated workflow from main after the release images are published.
gh workflow run kubernetes-staging-manifest-validation.yml \
  --ref main -f deploy=true -f confirm=arima-staging -f image-tag=<published tag>

# Verify context before any manual operation; expected context is the staging context.
kubectl config current-context
kubectl auth can-i create deployments -n arima-staging

# Render the template only to inspect resources; its digests are placeholders.
kubectl kustomize k8s/staging

# For a reviewed manual deploy, copy the manifests to a temporary directory
# outside the repository and replace both digest placeholders in the copy's
# kustomization.yaml with the published release digests. Keep namespace.yaml
# in the validation copy: fetch the live approved NetworkPolicies, combine
# them with the pinned render (flattening List wrappers), and run the full
# deploy preflight. Fail closed on any error.
TEMP_STAGING_DIR="$(mktemp -d)/staging"
cp -R k8s/staging/. "$TEMP_STAGING_DIR/"
# Pin both digests in "$TEMP_STAGING_DIR/kustomization.yaml" (never the checked-in file).
kubectl kustomize "$TEMP_STAGING_DIR" > /tmp/arima-staging-rendered.yaml
kubectl get networkpolicy -n arima-staging -o yaml > /tmp/arima-staging-live-networkpolicies.yaml
python3 - <<'PY'
import yaml

def load(path):
    with open(path, encoding="utf-8") as handle:
        return list(yaml.safe_load_all(handle))

docs = [doc for doc in load("/tmp/arima-staging-rendered.yaml") if doc is not None]
for doc in load("/tmp/arima-staging-live-networkpolicies.yaml"):
    if not isinstance(doc, dict):
        continue
    items = doc.get("items")
    if isinstance(items, list):
        docs.extend(item for item in items if isinstance(item, dict) and item.get("kind") == "NetworkPolicy")
    elif doc.get("kind") == "NetworkPolicy":
        docs.append(doc)
with open("/tmp/arima-staging-preflight.yaml", "w", encoding="utf-8") as handle:
    yaml.safe_dump_all(docs, handle, sort_keys=False)
PY
python3 scripts/operations/staging-deploy-preflight.py /tmp/arima-staging-preflight.yaml

# Strip namespace.yaml only from the temporary apply set, then dry-run and apply.
TEMP_APPLY_DIR="$(mktemp -d)/staging-apply"
cp -R "$TEMP_STAGING_DIR"/. "$TEMP_APPLY_DIR"/
sed -i '/^  - namespace\.yaml$/d' "$TEMP_APPLY_DIR/kustomization.yaml"
kubectl apply --dry-run=server -k "$TEMP_APPLY_DIR"
kubectl apply -k "$TEMP_APPLY_DIR"
kubectl rollout status deployment/arima-api -n arima-staging --timeout=5m
kubectl rollout status deployment/arima-outbox-worker -n arima-staging --timeout=5m
kubectl get pods,svc,pdb -n arima-staging
```

Never run these commands with a production context. The workflow fails closed when a deployment is requested but `KUBE_CONFIG_STAGING`, `STAGING_KUBE_CONTEXT`, `confirm=arima-staging`, the manual-dispatch `image-tag` or caller digests are missing, or the request targets a ref other than `main`.

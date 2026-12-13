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
- Network isolation: a NetworkPolicy is intentionally not fabricated before the staging CNI, PostgreSQL destination/port, DNS path and approved webhook egress are known. This is a deployment blocker: before applying workloads, define and validate default-deny ingress/egress plus narrowly scoped API/worker and DNS/database/webhook exceptions. Do not use broad `0.0.0.0/0` egress as a substitute.
- Worker: one replica until receiver-side idempotency and multi-worker fencing/recovery have passed staging tests.

## 2. Repository artifacts

- `k8s/staging/namespace.yaml`: isolated namespace.
- `k8s/staging/kustomization.yaml`: staging resource composition and image references.
- `k8s/staging/api.yaml`: API Deployment, ClusterIP Service and PodDisruptionBudget.
- `k8s/staging/outbox-worker.yaml`: separate worker Deployment.
- `docs/architecture/adr/ADR-011-kubernetes-staging-platform.md`: accepted staging decision and boundaries.

The image digests in the checked-in Kustomize file are deliberately invalid zero-digest placeholders. This makes the manifests non-deployable until an operator replaces both with the exact GHCR image digests produced by the approved build. Do not deploy a mutable tag.

## 3. Required staging inputs

These are environment prerequisites, not values to invent or commit:

| Input | Requirement |
|---|---|
| Kubernetes cluster | Dedicated staging cluster or an explicitly isolated staging cluster context; supported Kubernetes version and functioning CNI |
| Namespace | `arima-staging` |
| GHCR | Published API and worker images, pinned by digest; pull access configured if packages are private |
| PostgreSQL | Dedicated staging database on a supported PostgreSQL version; TLS required |
| Database identities | Separate API runtime, outbox worker and Alembic migration roles; runtime/worker are non-owner, non-superuser, NOBYPASSRLS |
| OIDC | Staging issuer, JWKS URL, audience and tenant claim; staging-only users/tenants |
| Webhook receiver | Staging HTTPS endpoint, receiver verification key/secret and deduplication store |
| Secret delivery | Approved external secret manager or out-of-band Kubernetes Secret creation |
| Observability | Centralized structured logs, metrics collection, alert destination and retention policy |
| Recovery | Staging backup/snapshot policy and tested restore destination |

Do not send cluster credentials, kubeconfig contents, database URLs or secret values into chat or commit them to the repository. Use the organization's secret manager and a namespace-scoped deployment identity.

## 4. Configuration contract

Create Kubernetes Secret `arima-api-secrets` in `arima-staging` with:

- `RUST_DATABASE_URL`: staging PostgreSQL URL using the API runtime role.
- Do not include admin or migration credentials.

Create Kubernetes Secret `arima-outbox-worker-secrets` with:

- `ARIMA_OUTBOX_DATABASE_URL`: staging PostgreSQL URL using the worker role.
- `ARIMA_OUTBOX_WEBHOOK_URL`: staging-only HTTPS receiver URL; no credentials, query string or fragment.
- `ARIMA_OUTBOX_WEBHOOK_SECRET`: at least 32 characters, unique to staging and shared only with the staging receiver.

The API ConfigMap contains non-secret settings: `PORT=10000`, `RUST_LOG=info`, staging `SUPABASE_URL`, `SUPABASE_JWKS_URL`, `ARIMA_OIDC_AUDIENCE=authenticated`, and `ARIMA_OIDC_TENANT_CLAIM=tenant_id`. Confirm the issuer matches the staging token's exact `iss`; set `ARIMA_OIDC_ISSUER` explicitly if issuer derivation from `SUPABASE_URL` is not exact.

Worker non-secret settings are bounded: poll interval 1000 ms, batch size 20, lease 60 seconds, max attempts 10, base retry delay 2 seconds, max retry delay 900 seconds, max in-flight 8. Tune only with measured staging results.

Worker health contract: `ARIMA_OUTBOX_HEALTH_PORT=10001`; `/health/live` reports process liveness and `/health/ready` performs a bounded PostgreSQL `SELECT 1` readiness check. Kubernetes startup, liveness and readiness probes target these endpoints. A failed database readiness check removes the worker from readiness without conflating it with process liveness.

The deployment manifests intentionally reference Secrets and ConfigMaps by name; they do not create Secret objects or embed secret values.

## 5. Build and publish

1. Qualify the exact commit with the repository's Rust/PostgreSQL, Python parity, RLS, outbox and recovery workflows.
2. Build both images from the repository root:
   - `docker build -f rust-api/Dockerfile -t ghcr.io/nyeinpyaesone-ui/arima-rust-api:<commit> .`
   - `docker build -f Dockerfile.outbox-worker -t ghcr.io/nyeinpyaesone-ui/arima-outbox-worker:<commit> .`
3. Run vulnerability scans and generate SBOM/provenance. Fail the release on critical/high findings unless an exception is documented and approved.
4. Push to GHCR from a trusted protected-branch workflow with minimum `packages: write` permission. Do not expose a PAT or registry credential to pull-request code.
5. Record the registry-reported immutable digests. Update `k8s/staging/kustomization.yaml` to use those digests and review the rendered output.

No image-publishing or cluster-deployment workflow is enabled by this plan yet; credentials, environment approvals and cluster identity must be configured and reviewed first.

## 6. Staging deployment sequence

1. Verify the selected kube context and cluster identity with the platform owner; stop if the context is production.
2. Confirm namespace `arima-staging` is isolated and the deployment identity cannot access production namespaces or secrets.
3. Create/verify the ConfigMap and the two Secrets out-of-band.
4. Provision the staging PostgreSQL database, TLS, roles and grants. Verify the API and worker roles are NOBYPASSRLS, not table owners and not members of the migration role.
5. Take a staging database snapshot. Run the existing Alembic upgrade using a one-off migration job or controlled operator session with `MIGRATION_DATABASE_URL`; verify the expected Alembic head and runtime ACL scripts. Do not run migrations from API startup.
6. Render and validate manifests; inspect image digests, namespaces, Secret references, resource limits and service exposure.
7. Apply the namespace and resources to staging only.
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

- API/worker rollback: redeploy the last known-good immutable image digests; do not use a mutable tag.
- Database rollback: prefer tested forward-fix unless the exact migration has a reviewed downgrade and data-loss analysis. Restore from the staging snapshot only through the approved recovery procedure.
- Worker rollback: stop new delivery, preserve outbox rows and leases, deploy the previous worker digest, then reconcile pending and dead-letter events. Receiver idempotency must prevent duplicate side effects.
- Never roll back by deleting posted journals, stock movements, audit records or outbox evidence.
- Keep production completely outside the staging rollback procedure.

## 9. Production boundary

This plan does not authorize production cluster creation, production database changes, Render/Vercel changes, DNS/TLS changes, traffic shifting, secret rotation, Python removal or Rust production cutover. Those require a separate production ADR/change record, independent security/domain/accounting review, backup/restore evidence and explicit release approval.

## 10. Operator commands (after prerequisites are supplied)

```bash
# Verify context before any operation; expected context is the named staging context.
kubectl config current-context
kubectl auth can-i get pods -n arima-staging

# Render locally; inspect images and Secret references before apply.
kubectl kustomize k8s/staging

# Validate against the actual cluster API without persisting changes.
kubectl apply --dry-run=server -k k8s/staging

# Only after the staging approval gate:
kubectl apply -k k8s/staging
kubectl rollout status deployment/arima-api -n arima-staging --timeout=5m
kubectl rollout status deployment/arima-outbox-worker -n arima-staging --timeout=5m
kubectl get pods,svc,pdb -n arima-staging
```

Never run these commands with a production context.

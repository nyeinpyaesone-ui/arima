# ADR-011: Kubernetes as the authoritative ARIMA staging platform

- Status: Accepted
- Date: 2026-12-09
- Scope: isolated staging deployment and qualification only
- Supersedes: the Kubernetes deferral in the v0.1.0 roadmap only for staging infrastructure; does not authorize production migration or cutover.

## Context

ARIMA's canonical backend is Rust/Axum with PostgreSQL as the authoritative business and financial store. The existing production runtime remains on the Python/FastAPI compatibility path. At the time this decision was made, the repository had Rust API and outbox-worker container build definitions but no Kubernetes manifests or qualified Kubernetes environment. The repository now contains staging manifests under `k8s/staging/`, including a default-deny NetworkPolicy and backup CronJob; their presence is not evidence of a provisioned or qualified cluster. The project owner selected Kubernetes as the authoritative hosting platform for isolated staging only.

## Decision

1. Kubernetes is the authoritative target for ARIMA staging. Container images are published to GitHub Container Registry (GHCR) and deployed by immutable digest.
2. Staging uses the Rust API and the separately built Rust outbox worker. Both connect only to a dedicated staging PostgreSQL database using separate least-privilege runtime identities. Alembic remains the only schema migration authority.
3. PostgreSQL is provisioned and operated as an isolated managed/external staging database for the first staging iteration; do not place authoritative ERP data on an unqualified in-cluster database.
4. Secrets are provisioned out-of-band into Kubernetes Secrets or an approved external-secrets integration. No secret values, kubeconfigs, cluster credentials or production endpoints enter GitHub Actions logs or repository files.
5. Staging is isolated by namespace, database, credentials, OIDC configuration and webhook receiver. No staging component may use production credentials, production database endpoints, or production webhook destinations.
6. Start with two API replicas and one outbox worker replica. The worker remains at one replica until multi-worker lease/fencing and receiver-idempotency behavior is demonstrated in staging.
7. The first iteration exposes only an internal ClusterIP service. Ingress, DNS, TLS, WAF and public access are deferred until an approved staging domain and ingress controller are selected.
8. CI validates manifests and builds/tests images. Image publishing and cluster deployment are separate gated jobs. A deployment job requires an explicit staging environment approval and a cluster identity scoped to the staging namespace.
9. The Python production runtime, Render service, Vercel project, production database, DNS and production secrets remain unchanged.

## Explicitly out of scope

- Production cluster provisioning, production traffic migration, DNS or ingress cutover.
- Production database migration or schema writes.
- Switching the root Dockerfile or removing Python/FastAPI.
- Enabling an identity-provider tenant hook remotely or changing production Auth configuration.
- Introducing Redis, a message broker, service mesh, Helm, operators or GPU/NVIDIA workloads without a separate demonstrated requirement.
- Treating the current browser preview as a production-ready ERP frontend.

## Staging release gates

A staging deployment is eligible only when all of the following evidence is attached to the exact source commit and image digests:

- Exact-head Rust, Python parity, PostgreSQL/RLS, outbox ACL/recovery and image build checks pass.
- API and worker images are non-root, scanned, and published with SBOM/provenance evidence.
- A dedicated staging PostgreSQL instance is provisioned; runtime and worker roles are non-owner, non-superuser and NOBYPASSRLS; the migration identity is separate.
- The existing Alembic lineage is applied through a controlled staging migration task with backup/snapshot and post-migration verification.
- Staging OIDC issuer, audience, JWKS and tenant claim are configured and tested using staging identities only.
- The outbox receiver verifies the signed delivery token, replay window and idempotency key; failure/retry/dead-letter/recovery scenarios pass.
- Health probes, resource requests/limits, logs, metrics, alerts and operator access are verified.
- Backup/restore and application rollback are rehearsed in staging.
- A release record identifies commit SHA, image digests, schema revision, test evidence, approvers and rollback procedure.

Passing staging gates does not authorize production cutover. Production requires a separate ADR/change approval and explicit release authorization.

## Consequences

- Kubernetes staging manifests and an operator runbook are maintained under `k8s/staging/` and `docs/software/operations/KUBERNETES-STAGING-PLAN.md`.
- The first deployment is intentionally internal-only and must not be applied until cluster access, staging database, secret material and immutable image digests are supplied.
- Existing production infrastructure is deliberately untouched.

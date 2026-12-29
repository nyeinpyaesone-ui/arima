# DevOps audit — ARIMA

> Historical audit snapshot — retained for traceability only. Per AGENTS.md, it does not override current source documents and does not qualify any commit newer than the HEAD cited inside.
## Summary: 1 critical · 2 major · 2 minor

Static review at HEAD `f564f07` (origin/main). No containers, tests, cluster, network calls, or live databases were executed; every finding is anchored to repo files and a reproducible condition. Unchanged/verified controls are not restated. This is a **pre-provision review**: the live host/cluster is not reachable, so infrastructure-level checks (ssh_key_only, firewall, services, timers, backup_restore_test, staging_reachable) cannot be executed and are reported as open gaps rather than re-verified.

---

### [CRITICAL] No scheduled PostgreSQL backup and no proven restore drill against real data
- Area: backup / recovery
- Location: `docs/operations/production-runbook.md:62,90` (gap #4); `scripts/qualification/postgres-recovery-smoke.sh:1-80`
- Gap: Only a backup *strategy* is documented (continuous WAL archiving/PITR, RPO ≤ 15 min / RTO ≤ 4 h, daily + weekly, 35 daily + 12 monthly restore points, offsite copy, separate backup keys). No scheduled backup automation exists in the repo — no Kubernetes CronJob, no systemd timer, no backup workflow. `grep` over `k8s/` returns no `CronJob`/`schedule:`/`NetworkPolicy`; `grep` over `scripts/` finds no backup/restore job. The only executable restore check is `postgres-recovery-smoke.sh`, which is disabled unless `ARIMA_ENABLE_RECOVERY_SMOKE=1` (lines 4-5), refuses any database not on loopback named `arima_ci|arima_rust_test|arima_dev` (lines 45-48), and never touches a hosted/staging database. No restore script and no recorded restore evidence exist.
- Repro/condition: Search the repo for a backup CronJob/timer/workflow and a restore script — none. Confirm `postgres-recovery-smoke.sh` never targets a staging/production database (it is loopback-only and database-allowlisted).
- Consequence: The PostgreSQL data tier has no scheduled backup and no proven restore. Any data-loss incident (volume/disk loss, corruption, destructive migration) would be unrecoverable without improvised provider-console heroics; the documented RPO/RTO is unverifiable. This is phase-7 provision work and blocks cutover to any data-bearing staging/production deployment.
- Fix: Implement scheduled database backups (managed PITR with offsite encrypted copy, or a Kubernetes CronJob/operator writing offsite backups with separate keys), add a restore script and a documented, rehearsed restore drill (restored DB, `alembic current` == head, RLS/ACL checks, measured RTO) as a gate before operations sign-off and before any data-bearing deployment.

---

### [MAJOR] No external uptime check, alert delivery channel, or on-call runbook
- Area: monitoring / alerting
- Location: `docs/operations/production-runbook.md:63,89` (gap #3); `docs/operations/monitoring-template.md:1-26` (unpopulated template, `$ALERT_CHANNEL` and `$BASE_URL` placeholders); `k8s/staging/api.yaml:79-98` and `k8s/staging/outbox-worker.yaml:45-63` (Kubernetes liveness/readiness probes only)
- Gap: `/health/live`, `/health/startup`, `/health/ready` and the worker `/health/live|ready` exist and are probed by Kubernetes, but there is no external uptime check, no alert destination/channel, no scrape/alert rules for `/metrics` or worker metrics (outbox pending age, dead letters, lease expiry), and no on-call/escalation runbook. `/metrics` is correctly internal-only (ClusterIP, no Ingress) but alerting/scrape configuration is unimplemented. `monitoring-template.md` is a template, not configured monitoring.
- Repro/condition: Stop the staging API or database; no external check fires an alert to a real channel (none is configured; `$ALERT_CHANNEL` is an owner input).
- Consequence: An API/DB/worker outage or growing outbox backlog is discovered by users or a later manual check, not by an alert firing to a real channel; MTTR is unbounded and on-call ownership is undefined; staging cannot pass the Operations gate (`docs/operations/KUBERNETES-STAGING-PLAN.md:140`).
- Fix: Add external uptime checks on `/health/live` + `/health/ready` (and key URLs) from outside the cluster, wire alert rules for health, DB readiness, outbox pending age/dead letters, and worker readiness to a named real channel (PagerDuty/Slack/email) with an on-call rotation, and document the on-call runbook. Populate `monitoring-template.md` with real `$BASE_URL`/`$ALERT_CHANNEL`. Keep `/metrics` excluded from any future ingress.

---

### [MAJOR] No default-deny NetworkPolicy manifest; staging is not deployable
- Area: deployment / network
- Location: `k8s/staging/` (no NetworkPolicy file; `kustomization.yaml:1-12` lists no NetworkPolicy resource); `scripts/operations/staging-deploy-preflight.py:153-190` (requires a default-deny policy selecting all pods with `policyTypes: [Ingress, Egress]` and no rules, and rejects broad CIDRs); `tests/test_staging_deploy_preflight.py:226-236` (asserts the checked-in template keeps zero digests and **no** NetworkPolicy); `.github/workflows/kubernetes-staging-manifest-validation.yml:345-348` (deploy job refuses when no NetworkPolicy exists in the namespace)
- Gap: No default-deny NetworkPolicy exists. The preflight fails closed without one, and the deploy job will not apply if no NetworkPolicy is present in `arima-staging`. Until an operator supplies an approved default-deny policy plus narrow exceptions (API→PostgreSQL, API→OIDC/JWKS, worker→webhook receiver, DNS), staging workloads would have unrestricted pod-to-pod communication and cannot be deployed.
- Repro/condition: `kubectl kustomize k8s/staging` and grep for `kind: NetworkPolicy` returns nothing; `staging-deploy-preflight.py` on any rendered set without a default-deny policy exits 1 with "default-deny policy ... is required".
- Consequence: Staging is not deployable today (documented blocker, by design); the default-deny requirement that would bound blast radius is unimplemented; any future deploy without it exposes all pods to unrestricted intra-namespace traffic.
- Fix: Author a default-deny NetworkPolicy (and narrow egress/ingress exceptions) in `k8s/staging/`, add it to `kustomization.yaml`, and validate with `staging-deploy-preflight.py --network-policies-only` plus the CI live-policy check. Document the CNI/DB destination/port/DNS/webhook-egress decisions the policy depends on.

---

### [MINOR] Docker Hub credentials not configured; secondary publish path disabled (and can block release creation)
- Area: deploy / container publishing
- Location: `.github/workflows/dockerhub-publish.yml:53-56` (fails closed if `DOCKER_USER` is empty); `.github/workflows/reusable-container-publish-dockerhub.yml:172-173` (login uses `secrets.DOCKER_USER`/`secrets.DOCKER_PASSWORD`); `release.yml:290-304` (`create-release` needs `dockerhub-publish.outputs`)
- Gap: `secrets.DOCKER_USER`/`secrets.DOCKER_PASSWORD` are not set, so the Docker Hub publish path is disabled. A tag push would fail at `resolve-tags` ("secrets.DOCKER_USER is not configured") and the `dockerhub-publish` job would fail; because `create-release` needs `dockerhub-publish.outputs.api_digest`/`worker_digest` (`release.yml:101`, `:138-139`), release creation is blocked until credentials are configured. Login uses `docker/login-action` (not `-p` on the command line — good) and tags are validated by regex (good). GHCR publishing remains functional.
- Repro/condition: Push a release tag with `secrets.DOCKER_USER` unset → `resolve-tags` exits 1; `dockerhub-publish` job fails; `create-release` is skipped.
- Consequence: The Docker Hub secondary registry cannot publish images; release publication is blocked until the owner configures the two repository secrets (a known pending input, not a code flaw). Failure is closed-safe (no partial publish, no release without digests).
- Fix: Configure `secrets.DOCKER_USER`/`secrets.DOCKER_PASSWORD` in repository settings, or decouple `create-release` from `dockerhub-publish` until the credentials are ready. Record as an owner input; GHCR remains the primary registry.

---

### [MINOR] `:latest` is a mutable tag published on every main push (Docker Hub only)
- Area: deploy / image immutability
- Location: `.github/workflows/dockerhub-publish.yml:64-66` (main push publishes `:<short-sha>` + `:latest`)
- Gap: `:latest` is mutable and retargeted on every main push, contradicting "build once, promote one immutable artifact" for any consumer that pulls `:latest`. This is contained: GHCR publishing (used by staging) does not publish `:latest`; staging deployments are digest-pinned via `k8s/staging/kustomization.yaml:9-12` overrides, and `staging-deploy-preflight.py:67-84` rejects `:latest` and requires `@sha256:<64-hex>` digests. So `:latest` is never deployed to staging.
- Repro/condition: Two main pushes retarget `docker.io/<user>/arima-rust-api:latest` to different short-shas; a consumer pulling `:latest` receives a non-deterministic image.
- Consequence: Non-deterministic image for `:latest` consumers; the immutability guarantee applies only to short-sha, version, and digest-pinned tags.
- Fix: Either stop publishing `:latest`, or document it strictly as a convenience pointer and restrict all deployments to digest-pinned or immutable short-sha/version tags (already the case for staging).

---

## Verified as OK (no findings)

- **GHCR container publishing** — `.github/workflows/reusable-container-publish.yml`: digest-pinned, SBOM/provenance (`provenance: true`, `sbom: true`), digest verification after push via `docker buildx imagetools inspect` (lines 213-265), tag validation against the expected repository (lines 72-92), login via `docker/login-action` with `github.token` (no `-p` on CLI). Immutable, verifiable artifact.
- **Docker Hub publishing mechanics** — `reusable-container-publish-dockerhub.yml` mirrors GHCR: provenance/SBOM, post-push digest verification, tag validation, `docker/login-action` (not `-p`). Fails closed when `secrets.DOCKER_USER` is unset (`dockerhub-publish.yml:53-56`). Only gap is the missing credentials (reported as MINOR above).
- **Release tagging** — `release.yml:286-288` and `dockerhub-publish.yml:69-71` publish release tags as `:<version>` (immutable per release); `:latest` appears only on main pushes (reported as MINOR above).
- **Secret scanning (CI)** — `.github/workflows/secret-scan.yml`: checksum-pinned gitleaks v8.30.1 (`GITLEAKS_SHA256` line 31), full-history scan (`fetch-depth: 0`) on push/PR to `main` and `workflow_dispatch`, `gitleaks git --redact --verbose --exit-code 1`. This addresses the prior "no server-side secret scan" gap. Branch-protection enforcement (making it a required check) is a repository setting and **cannot be verified from source** — owner action (see Notes).
- **Pre-commit secret scan** — `.pre-commit-config.yaml:11-13`: gitleaks v8.30.1 client-side; documented as convenience, not enforcement (no `.git/hooks/pre-commit` installed; CI job is the backstop).
- **No committed secrets** — `.env.example` uses `GENERATED_BY_SETUP_SCRIPT` placeholders and `.example.invalid` OIDC issuer; no real credentials in the repo.
- **Rollback** — `kubernetes-staging-manifest-validation.yml:514-642` records pre-deploy revisions (`PREV_*_REVISION`) and rolls back on failure/cancellation (deletes first-deployment Deployments or `rollout undo` to the previous revision, then smoke-tests liveness); `docs/operations/KUBERNETES-STAGING-PLAN.md:147-149` documents database rollback (prefer tested forward-fix), worker rollback (preserve outbox rows/leases, redeploy previous digest, reconcile pending/dead-letter), and "never delete posted journals, movements, audit, outbox evidence."
- **Staging deploy preflight** — `staging-deploy-preflight.py` is fail-closed: immutable `@sha256` digests required, zero-digest placeholders rejected, mutable tags rejected, default-deny NetworkPolicy required, broad CIDRs rejected, restricted namespace labels, pod hardening, `ClusterIP`-only services, no public Ingress/LoadBalancer/hostNetwork/privileged. `kubernetes-staging-manifest-validation.yml:139-148` confirms the checked-in template *fails* preflight intentionally; `:479-506` runs full preflight on the pinned render + live NetworkPolicy before `kubectl apply`; `:508-512` server dry-run. `tests/test_staging_deploy_preflight.py:226-236` locks in the "zero digests, no NetworkPolicy" checked-in state.
- **Image immutability at deploy** — Base k8s manifests reference `:staging` (`api.yaml:59`, `outbox-worker.yaml:39`) with `imagePullPolicy: Always`, but they carry explicit comments (api.yaml:57-58) that they must only be applied through kustomize/gated deploy (digest-pinned), never `kubectl -f`; CI overrides them with real digests (`kubernetes-staging-manifest-validation.yml:364-465`) and greps for `@sha256:` in the rendered output (lines 167-168).
- **Health endpoints** — `/health/live`, `/health/startup`, `/health/ready` (API); worker `/health/live|ready` on port 10001; `ready` = `SELECT 1`, live/startup have no DB. Staging probes target the correct paths (`api.yaml:79-98`, `outbox-worker.yaml:45-63`).
- **`/metrics` internal-only** — Unauthenticated, loopback via Nginx, ClusterIP service, no Ingress (`production-runbook.md:45`); public ingress must exclude it.
- **Domain/TLS** — N/A at this stage: staging is ClusterIP-only with no Ingress and no public hostname (`production-runbook.md:41-42`); www→apex/http→https canonicalization is deferred until an ingress exists. Legacy-path redirects: none needed (`production-runbook.md:44`).
- **Email deliverability** — N/A: the application sends no mail (no SMTP client, sender, relay, or template in `app/`, `rust-api`, or `web`) (`production-runbook.md:71`).
- **Resource limits** — API (`api.yaml:99-105`) and worker (`outbox-worker.yaml:84-90`) declare requests and limits; enforced by preflight (`staging-deploy-preflight.py:140-142`).
- **Pod hardening** — non-root 10001, RuntimeDefault seccomp, `allowPrivilegeEscalation: false`, `readOnlyRootFilesystem: true`, capabilities drop ALL, `automountServiceAccountToken: false`, PDB `minAvailable: 1` — enforced by preflight (`staging-deploy-preflight.py:90-142`).

---

## Notes / owner actions (not verifiable from source, not counted as findings)

- **Branch protection for secret scan** — `secret-scan.yml` runs on push/PR to `main`, but whether it is a *required* status check under branch protection/rulesets is a GitHub repository setting; confirm via API and record in the runbook (`production-runbook.md:23` already flags this).
- **Pending phase-7 inputs** — `KUBE_CONFIG_STAGING` secret, `STAGING_KUBE_CONTEXT` variable, real GHCR digests, approved staging OIDC issuer, `ARIMA_OIDC_CLIENT_ID`, `arima-api-secrets`/`arima-outbox-worker-secrets` Secrets, default-deny NetworkPolicy, backup destination, alert channel, external uptime target. These are tracked in `.ship/state.yml` (phase 7, BLOCKED) and `production-runbook.md:92-107`.
- **Docker Hub release block** — `create-release` depends on `dockerhub-publish.outputs`; until `secrets.DOCKER_USER`/`DOCKER_PASSWORD` are configured, a tag push cannot complete a GitHub Release (GHCR path works independently). `v0.1.0` tag push is additionally blocked server-side (GH013).
- **HSTS / proxy security headers** — Gap #1 in the runbook (`production-runbook.md:87`): no HSTS and no proxy-level headers yet; staging has no proxy/ingress, so set these at the future ingress and exclude `/metrics`.

---

**Review scope note:** This is a pre-provision, source-only review. The live host/cluster is not reachable from this sandbox, so phase-7 infrastructure checks (ssh_key_only, firewall, services, timers, backup_restore_test, staging_reachable) are reported as open gaps rather than re-verified against a live system.

**Result file:** `audits/devops-review.md` — 1 critical · 2 major · 2 minor.

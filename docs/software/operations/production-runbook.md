# Production readiness runbook (phase 6)

Scope: ARIMA at release-imminent, **staging-only** state. This is the filled prod-prep checklist; it
does not authorize production deployment, a hosted schema change, or release publication. Procedure
detail stays in the canonical documents it points at — this file records what exists, what is
verified, what is deliberately N/A, and what is blocked on the owner.

- Evidence base: repository inspection at `ef7f48d` (2026-12-22), no cluster, no database, no CI run
  executed for this checklist. Per-item evidence logs: `.ship/logs/6-prod_prep/`.
- Release state: gates G0–G5 passed on `9eb7d2b`; G6 partial (C4 items open); G7 owner-owned and out
  of scope. `v0.1.0` tag push is blocked server-side (GH013, GitHub Support ticket only path).
- Production runtime of record remains the Python service on Railway per
  `docs/software/operations/secure-deployment-onboarding.md`; Rust production cutover is excluded by ADR-011.

Status legend: **done** = present and verified in repo; **N/A** = not applicable now, reason given;
**owner** = requires owner-supplied value/access/decision; **gap** = missing, recorded as a finding.

## 1. CI / paved road

| Item | Status | Evidence / reason |
|---|---|---|
| CI has real build/test/lint jobs, no placeholders | done | `.github/workflows/arima-core-qualification.yml` — jobs `Rust compile and release build`, `Rust and PostgreSQL qualification`, `Trusted qualification gate`; actionlint, fmt, clippy `-D warnings`, PG-backed tests, Python parity, image builds. No `.github/workflows/ci.yml` exists; this workflow is the equivalent and is the required-check source. |
| Server-side secret scanning (gitleaks history scan) in CI | done (static review; CI run pending) | `.github/workflows/secret-scan.yml` installs checksum-pinned gitleaks v8.30.1 and runs `gitleaks git --redact --verbose --exit-code 1` over full fetched history (`fetch-depth: 0`) on push/PR to `main` and manual dispatch. Requires branch protection to make it a required check (see row below). Local `.pre-commit-config.yaml` remains client-side convenience only; no `.git/hooks/pre-commit` is installed. |
| Secret-scan enforced via required branch protection | owner | Branch protection/rulesets are repository settings, not repo files; cannot be verified from source. `docs/software/operations/github-actions.md` instructs re-checking ruleset enforcement via API before relying on a merge gate. |
| Provisioning/deploy config as code | done | `k8s/staging/` (namespace, kustomization, API, worker, worker config, default-deny NetworkPolicy, backup CronJob), `scripts/operations/staging-deploy-preflight.py`, `release.yml`, `reusable-container-publish.yml`, `kubernetes-staging-manifest-validation.yml`. |
| Security scans wired | done | `dependency-security.yml` (cargo-deny advisories, PR dependency review, weekly cron) and `security-scans.yml` (cargo-audit + Trivy HIGH/CRITICAL on image-relevant changes). |

## 2. Services and configuration

| Item | Status | Evidence / reason |
|---|---|---|
| Required services listed with start commands | done | Staging topology in `docs/software/operations/KUBERNETES-STAGING-PLAN.md` §1: Rust API (2 replicas, `rust-api/Dockerfile`), outbox worker (1 replica, `Dockerfile.outbox-worker`), external PostgreSQL, staging OIDC issuer. No Redis/cache in staging — Redis is optional and never durable state. Local: `bash scripts/arima-rust.sh up`. |
| Prod/staging env vars enumerated | done | `docs/software/operations/environment-variables.md` (config inventory) and `KUBERNETES-STAGING-PLAN.md` §4 (API ConfigMap, `arima-api-secrets`, `arima-outbox-worker-secrets`). |
| Live keys set server-side only, perms `600` | owner | Staging values are created out-of-band (external secret manager or K8s Secret); the repo must never hold them. K8s Secret file-mode is not applicable; local `.devcontainer/.env` is written `0600` (`scripts/dev-env-setup.sh`). |
| Persistence chosen + migration path | done | PostgreSQL is authoritative; Alembic lineage head `0037_ap_hold_segregation`. Procedure: `docs/software/operations/pre-deployment-runbook.md` §2 (`MIGRATION_DATABASE_URL` + `ARIMA_DB_RUNTIME_USER`, then `grant-runtime-privileges.sql`, `rls-audit.sql`). No API-startup migrations. |

## 3. Network and domain

| Item | Status | Evidence / reason |
|---|---|---|
| TLS / reverse proxy in front | N/A now | Staging is ClusterIP only with no Ingress; hostname, ingress controller and certificate management are explicitly not selected (`KUBERNETES-STAGING-PLAN.md` §1). Local Compose nginx (`nginx/default.conf`) is dev-only. |
| Domain canonicalization (`www`→apex, `http`→`https`) | N/A now | No public staging or production hostname under this pipeline. Would be an ingress rule once a hostname exists; owner supplies domain and DNS access. |
| DNS records correct, Cloudflare proxied, WAF/Turnstile | N/A now / owner | No DNS record is managed from this repo; no public surface to put behind Cloudflare. |
| Legacy/renamed path redirects captured | done (none needed) | No legacy public paths. The Rust API serves `/app/` and the spec path is `/app`; no redirect matrix is required while the API is internal-only. Revisit with the ingress. |
| `/metrics` never publicly exposed | done (by construction) | `/metrics` is unauthenticated and internal-only; ClusterIP has no Ingress. Any future ingress must exclude it (`docs/software/integration/API-CONTRACT.md`). |

## 4. Security

| Item | Status | Evidence / reason |
|---|---|---|
| Security headers (X-Frame-Options, X-Content-Type-Options, Referrer-Policy, HSTS) | **gap** | Only the dev nginx sets `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy` (`nginx/default.conf`); no HSTS anywhere, and staging has no proxy layer yet. Must be set at the ingress when selected. |
| Internal/private services not exposed | done | ClusterIP only, no Ingress/LoadBalancer; `automountServiceAccountToken: false`; API and worker ports are container-internal. |
| Cloud metadata endpoint blocked (169.254.169.254) | owner | Applies only on a cloud VM/cluster with an IMDS. Default-deny egress manifest is checked in (`k8s/staging/network-policy.yaml`); blocking 169.254.169.254 and owner-approved narrow exceptions remain open in the live NetworkPolicy. |
| Webhook endpoints signature-verified | done for outbound / N/A inbound | Outbound worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; receivers dedupe on `Idempotency-Key`/`X-Arima-Event-Id` (`docs/software/operations/outbox-worker.md`). No inbound payment webhook route exists — provider settlement webhook/replay/reversal was deferred for v0.1.0 (2026-12-07 decision). |
| Pod hardening | done | `restricted`-profile settings in `k8s/staging/api.yaml` and `outbox-worker.yaml`: non-root 10001, RuntimeDefault seccomp, no privilege escalation, read-only root filesystem (API), dropped capabilities, resource requests/limits, PDB. Enforced by `staging-deploy-preflight.py`. |
| NetworkPolicy (default-deny + narrow exceptions) | **gap / owner** | Default-deny manifest checked in (`k8s/staging/network-policy.yaml`); preflight requires it and rejects empty/wildcard/broad rules. Approved narrow egress/ingress exceptions (CNI, DB destination/port, DNS, webhook egress) and live cluster policy validation remain owner-gated, so staging cannot deploy yet. |

## 5. Backups and operations

| Item | Status | Evidence / reason |
|---|---|---|
| Backup strategy defined (what/where/schedule) | done (strategy) / owner (implementation) | Target: continuous WAL archiving with PITR, RPO ≤ 15 min / RTO ≤ 4 h, daily incremental + weekly full, offsite copy, 35 daily + 12 monthly restore points, backup keys separate from primary (`docs/software/integration/ERP-REQUIREMENTS-PROPOSED-SECTIONS.md` §D12/§3). Staging: snapshot before migration + tested restore destination (`KUBERNETES-STAGING-PLAN.md` §3, §6.5). CI has a recovery smoke (`scripts/qualification/postgres-recovery-smoke.sh`, `ARIMA_ENABLE_RECOVERY_SMOKE=1`) — fixture-level, not a hosted backup. The scheduled timer and the real restore drill are phase-7/provision items. |
| Uptime checks on `/health` → alert channel | **gap / owner** | `/health/live`, `/health/startup`, `/health/ready` and worker `/health/live|ready` exist and are probed by Kubernetes. No external uptime check, no alert destination, no on-call runbook (`ERP-IMPLEMENTATION-ROADMAP.md` open item). Owner supplies provider + channel. |
| Log access documented | done | Kubernetes: `kubectl logs deployment/arima-api -n arima-staging`, `kubectl logs deployment/arima-outbox-worker -n arima-staging`. Local: `docker compose --file .devcontainer/compose.yaml logs`. Structured JSON is the default (`ARIMA_LOG_FORMAT=text` for text). |
| Rollback path | done | Deploy job records prior revisions and rolls back on failure; database rollback prefers tested forward-fix; worker rollback preserves outbox rows/leases; never delete posted journals, movements, audit or outbox evidence (`KUBERNETES-STAGING-PLAN.md` §8). |

## 6. Email deliverability

| Item | Status | Evidence / reason |
|---|---|---|
| SPF/DKIM/DMARC + SMTP relay | N/A | The application sends no mail: no SMTP client, sender identity, relay or mail template exists anywhere in `app/`, `rust-api/` or `web/`. Revisit only if notifications/email are introduced. |

## 7. Gate to phase 7/8

- Runbook checklist complete: every box is done, N/A with a reason, or recorded as a gap/owner item.
- Backup **strategy** defined; timer + restore drill remain phase-7 provision work.
- Staging deployment remains blocked until the owner supplies: kubeconfig (`KUBE_CONFIG_STAGING`),
  `STAGING_KUBE_CONTEXT`, staging PostgreSQL with separate runtime/worker/migration/read-only AI roles, staging OIDC
  issuer, approved webhook receiver, secret delivery, observability/alert destination, backup/restore
  destination, and approved NetworkPolicy configuration (live default-deny policy plus narrow exceptions).
- Production: no cluster, credential, domain or cutover action is authorized. G6 sign-off and G7
  cutover are owner decisions; release publication stays tag-driven and currently blocked by the
  `v0.1.0` GH013 server-side restriction.

## Open gaps recorded by this runbook

1. No HSTS and no proxy-level security headers for staging; headers exist only in dev nginx.
2. No external uptime check, alert channel or on-call runbook.
3. Backup CronJob exists in `k8s/staging/backup-cronjob.yaml` but requires owner-supplied `BACKUP_DESTINATION` and `arima-api-secrets` secret; no live restore drill has been performed yet.
4. Default-deny NetworkPolicy exists in `k8s/staging/network-policy.yaml` but requires owner-supplied narrow egress/ingress exceptions (CNI, DB destination/port, DNS, webhook egress) before staging can deploy.

## Phase 7 provisioning progress (Kubernetes staging; in-progress, owner-gated)

ADR-011 selects Kubernetes as the only accepted staging platform. Do not treat a VM, SSH/systemd host, standalone Compose slot, or host firewall checklist as an alternate staging deployment model. Such infrastructure would require a separate accepted decision and must not be provisioned as part of this gate.

| Requirement | Repository state | Remaining owner action |
|-------------|-------------------|------------------------|
| Kubernetes access | Workflow and namespace-scoped deployment path exist; no live cluster qualification is recorded here | Supply `KUBE_CONFIG_STAGING` and a non-production `STAGING_KUBE_CONTEXT` through the staging GitHub Environment |
| Staging database and identities | Application uses PostgreSQL; staging topology is documented | Provision isolated staging PostgreSQL and separate runtime, worker, migration and read-only AI roles; verify non-owner, non-superuser, `NOBYPASSRLS` runtime identities |
| Staging identity and integration | Configuration contracts are documented | Supply staging OIDC issuer/JWKS/tenant claim, approved HTTPS webhook receiver and out-of-band secret delivery |
| Immutable release images | Tag-driven GHCR publishing and digest handoff are implemented | Publish and supply exact API and worker digests for the staging run |
| Network isolation | Default-deny template exists at `k8s/staging/network-policy.yaml`; preflight rejects unsafe rules | Confirm CNI and owner-approved narrow ingress/egress exceptions for DNS, database and webhook destinations; validate against the live cluster |
| Backup job | `k8s/staging/backup-cronjob.yaml` exists and schedules daily `pg_dump` | Supply `BACKUP_DESTINATION` and required secret; execute the job and complete a timed restore drill |
| Observability and recovery | Health probes and rollback workflow are present | Supply alert destination/on-call ownership; verify logs, alerting, application rollback and database restore in staging |
| Public ingress | Deliberately absent; staging services are ClusterIP-only | No ingress/domain/TLS work until separately approved; keep `/metrics` internal |

The phase-7 gate remains blocked until these Kubernetes staging inputs and exact-artifact qualification evidence are present. The default-deny manifest and backup CronJob are repository artifacts, not proof that live policy, scheduled backups or a restore drill have succeeded. See `.ship/handoffs/7-provision.yml` for the historical owner-input record; reconcile it against this ADR and the current staging plan before treating its checklist as active.

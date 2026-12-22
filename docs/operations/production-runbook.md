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
  `docs/operations/secure-deployment-onboarding.md`; Rust production cutover is excluded by ADR-011.

Status legend: **done** = present and verified in repo; **N/A** = not applicable now, reason given;
**owner** = requires owner-supplied value/access/decision; **gap** = missing, recorded as a finding.

## 1. CI / paved road

| Item | Status | Evidence / reason |
|---|---|---|
| CI has real build/test/lint jobs, no placeholders | done | `.github/workflows/arima-core-qualification.yml` — jobs `Rust compile and release build`, `Rust and PostgreSQL qualification`, `Trusted qualification gate`; actionlint, fmt, clippy `-D warnings`, PG-backed tests, Python parity, image builds. No `.github/workflows/ci.yml` exists; this workflow is the equivalent and is the required-check source. |
| Server-side secret scanning (gitleaks-style) in CI | **drafted / owner** | `.github/workflows/secret-scan.yml` adds pinned gitleaks v8.30.1 (`sha256:551f6fc8…470eb`) full-history `detect` on PRs/pushes to `arima`/`main` + `workflow_dispatch`, matching `.pre-commit-config.yaml`. Not yet verified green on GitHub nor enforced as a required status check; local gitleaks binary SIGILLs on this host and no local hook is installed, so `--no-verify` still bypasses the client hook. Owner action: verify the workflow is green and mark `secret-scan` a required check in branch protection/rulesets. |
| Secret-scan enforced via required branch protection | owner | Branch protection/rulesets are repository settings, not repo files; cannot be verified from source. `docs/operations/github-actions.md` instructs re-checking ruleset enforcement via API before relying on a merge gate. |
| Provisioning/deploy config as code | done | `k8s/staging/` (namespace, kustomization, API, worker, worker config), `scripts/operations/staging-deploy-preflight.py`, `release.yml`, `reusable-container-publish.yml`, `kubernetes-staging-manifest-validation.yml`. |
| Security scans wired | done | `dependency-security.yml` (cargo-deny advisories, PR dependency review, weekly cron) and `security-scans.yml` (cargo-audit + Trivy HIGH/CRITICAL on image-relevant changes). |

## 2. Services and configuration

| Item | Status | Evidence / reason |
|---|---|---|
| Required services listed with start commands | done | Staging topology in `docs/operations/KUBERNETES-STAGING-PLAN.md` §1: Rust API (2 replicas, `rust-api/Dockerfile`), outbox worker (1 replica, `Dockerfile.outbox-worker`), external PostgreSQL, staging OIDC issuer. No Redis/cache in staging — Redis is optional and never durable state. Local: `bash scripts/arima-rust.sh up`. |
| Prod/staging env vars enumerated | done | `docs/operations/environment-variables.md` (config inventory) and `KUBERNETES-STAGING-PLAN.md` §4 (API ConfigMap, `arima-api-secrets`, `arima-outbox-worker-secrets`). |
| Live keys set server-side only, perms `600` | owner | Staging values are created out-of-band (external secret manager or K8s Secret); the repo must never hold them. K8s Secret file-mode is not applicable; local `.devcontainer/.env` is written `0600` (`scripts/dev-env-setup.sh`). |
| Persistence chosen + migration path | done | PostgreSQL is authoritative; Alembic lineage head `0038_outbox_dead_letter_replay`. Procedure: `docs/operations/pre-deployment-runbook.md` §2 (`MIGRATION_DATABASE_URL` + `ARIMA_DB_RUNTIME_USER`, then `grant-runtime-privileges.sql`, `rls-audit.sql`). No API-startup migrations. |

## 3. Network and domain

| Item | Status | Evidence / reason |
|---|---|---|
| TLS / reverse proxy in front | N/A now | Staging is ClusterIP only with no Ingress; hostname, ingress controller and certificate management are explicitly not selected (`KUBERNETES-STAGING-PLAN.md` §1). Local Compose nginx (`nginx/default.conf`) is dev-only. |
| Domain canonicalization (`www`→apex, `http`→`https`) | N/A now | No public staging or production hostname under this pipeline. Would be an ingress rule once a hostname exists; owner supplies domain and DNS access. |
| DNS records correct, Cloudflare proxied, WAF/Turnstile | N/A now / owner | No DNS record is managed from this repo; no public surface to put behind Cloudflare. |
| Legacy/renamed path redirects captured | done (none needed) | No legacy public paths. The Rust API serves `/app/` and the spec path is `/app`; no redirect matrix is required while the API is internal-only. Revisit with the ingress. |
| `/metrics` never publicly exposed | done (by construction) | `/metrics` is unauthenticated and internal-only; ClusterIP has no Ingress. Any future ingress must exclude it (`AGENTS.md`, `KUBERNETES-STAGING-PLAN.md` §4). |

## 4. Security

| Item | Status | Evidence / reason |
|---|---|---|
| Security headers (X-Frame-Options, X-Content-Type-Options, Referrer-Policy, HSTS) | **gap** | Only the dev nginx sets `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy` (`nginx/default.conf`); no HSTS anywhere, and staging has no proxy layer yet. Must be set at the ingress when selected. |
| Internal/private services not exposed | done | ClusterIP only, no Ingress/LoadBalancer; `automountServiceAccountToken: false`; API and worker ports are container-internal. |
| Cloud metadata endpoint blocked (169.254.169.254) | owner | Applies only on a cloud VM/cluster with an IMDS. Staging NetworkPolicy is a documented blocker (default-deny egress not yet supplied); metadata blocking belongs in that policy. |
| Webhook endpoints signature-verified | done for outbound / N/A inbound | Outbound worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; receivers dedupe on `Idempotency-Key`/`X-Arima-Event-Id` (`docs/operations/outbox-worker.md`). No inbound payment webhook route exists — provider settlement webhook/replay/reversal was deferred for v0.1.0 (2026-12-07 decision). |
| Pod hardening | done | `restricted`-profile settings in `k8s/staging/api.yaml` and `outbox-worker.yaml`: non-root 10001, RuntimeDefault seccomp, no privilege escalation, read-only root filesystem (API), dropped capabilities, resource requests/limits, PDB. Enforced by `staging-deploy-preflight.py`. |
| NetworkPolicy (default-deny + narrow exceptions) | **gap / owner** | Intentionally absent until CNI, DB destination/port, DNS and approved webhook egress are known. The deploy preflight fails closed without it, so no deployment can slip through. |

## 5. Backups and operations

| Item | Status | Evidence / reason |
|---|---|---|
| Backup strategy defined (what/where/schedule) | done (strategy) / owner (implementation) | Target: continuous WAL archiving with PITR, RPO ≤ 15 min / RTO ≤ 4 h, daily incremental + weekly full, offsite copy, 35 daily + 12 monthly restore points, backup keys separate from primary (`docs/integration/ERP-REQUIREMENTS-PROPOSED-SECTIONS.md` §D12/§3). Staging: snapshot before migration + tested restore destination (`KUBERNETES-STAGING-PLAN.md` §3, §6.5). CI has a recovery smoke (`scripts/qualification/postgres-recovery-smoke.sh`, `ARIMA_ENABLE_RECOVERY_SMOKE=1`) — fixture-level, not a hosted backup. The scheduled timer and the real restore drill are phase-7/provision items. |
| Idempotency key retention + pruning | **done** | Migration `0027_idempotency_retention` + `0037_idempotency_retention_dry_run_audit`: operator-only `arima_prune_idempotency_keys(tenant_id, interval, batch_limit, dry_run)` with ≥30-day floor, batch 1–1000, excludes AI-linked and incomplete keys. Audit table `idempotency_prune_audit` records every invocation (dry-run + actual). Runtime role denied EXECUTE and DELETE. Kubernetes CronJob `arima-idempotency-prune` runs daily 03:00 UTC via `k8s/staging/idempotency-prune-cronjob.yaml` using `arima-maintenance` ServiceAccount. Dry-run logs preview; actual prunes and records audit. |
| Outbox dead-letter replay | **done** | Migration `0038_outbox_dead_letter_replay`: bounded replay with dry-run `arima_outbox_dead_letter_dry_run`, single `arima_outbox_dead_letter_replay`, batch `arima_outbox_dead_letter_batch_replay`; `replay_token` for idempotent replay; audit table `outbox_replay_audit` with forced RLS; runtime/outbox-worker/AI roles revoked. Qualification script `scripts/qualification/test-outbox-dead-letter-replay.sh` in CI. |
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
  `STAGING_KUBE_CONTEXT`, staging PostgreSQL with separate runtime/worker/migration roles, staging OIDC
  issuer, approved webhook receiver, secret delivery, observability/alert destination, backup/restore
  destination, and an approved default-deny NetworkPolicy.
- Production: no cluster, credential, domain or cutover action is authorized. G6 sign-off and G7
  cutover are owner decisions; release publication stays tag-driven and currently blocked by the
  `v0.1.0` GH013 server-side restriction.

## Open gaps recorded by this runbook

1. Secret-scan CI job drafted but not yet green/enforced as a required check, and no installed local pre-commit hook (highest-priority security gap).
2. No HSTS and no proxy-level security headers for staging; headers exist only in dev nginx.
3. No default-deny NetworkPolicy, so staging cannot deploy (by design, preflight fails closed).
4. No external uptime check, alert channel or on-call runbook.
5. Backup strategy is specified but no hosted backup job or restore drill exists yet.

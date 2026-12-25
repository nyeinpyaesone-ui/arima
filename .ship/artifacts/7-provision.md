# Phase 7 — Provision artifact (ARIMA ship pipeline, run 2bd72b84433c)

> **Historical snapshot — superseded for current staging architecture.** This artifact contains stale VM/SSH/systemd tasks and an obsolete claim that `k8s/staging/network-policy.yaml` is absent. ADR-011 selects Kubernetes staging; the current repository contains a default-deny NetworkPolicy and a backup CronJob. Their presence does not mean a cluster is provisioned or qualified. Use `docs/software/architecture/adr/ADR-011-kubernetes-staging-platform.md`, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`, `docs/software/operations/pre-deployment-runbook.md` and the current `production-runbook.md` Phase 7 table for active requirements. Retain the observations below as history only; do not execute the VM/SSH/systemd checklist or report the old missing-policy finding as current.

**Phase:** 7 provision  
**Date:** 2026-12-24  
**Commit:** 02ce193e0a901942e1cb6ef62ddaf19d5a3215e9 (worktree clean, main == origin/main)  
**Skill:** ship-provision (`/home/devuser/.config/opencode/ship-plugin/skills/ship-provision/SKILL.md`)  
**Status:** blocked (all 6 gate checks require owner-supplied infrastructure + credentials)  
**Context pack:** `.ship/context/2bd72b84433c/7-provision.yml`  
**Prior handoff:** `.ship/handoffs/6-prod_prep.yml` (phase 6 prod_prep, gate passed)

## Objective
Turn the staging target into a reachable, secured runtime: host provisioning, key-only SSH, systemd services + timers, firewall/NetworkPolicy, backup restore drill, and staging reachability. Record every step so the host/cluster is reproducible (`production_runbook.md`).

## What was done
No live provisioning was executed or claimed — this sandbox cannot reach a Kubernetes cluster, staging host, or external database, and no owner-supplied credentials exist in the repo (staging secrets, kubeconfig, cluster credentials and DB URLs must never enter chat, logs, or the repo). Per the phase-6 handoff: "Pipeline cannot advance until these exist. No code change unblocks provision."

Instead, I statically inspected every repo-side provisioning asset with file:line anchors and verified the fail-closed behavior of the deploy gate. Evidence: `.ship/logs/7-provision/provision-inspection.log` (this phase) and `.ship/logs/7-provision/blocked-state.log` (pre-existing, 2026-12-23).

## Gate required checks (phase 6 → 7) — status per check

| # | Check | Status | Basis |
|---|-------|--------|-------|
| 1 | ssh_key_only | BLOCKED | No VM/host, no ed25519 keypair, no ~/.ssh/config alias. Needs owner inputs: Staging VM/host (#10), SSH keypair (#11). Skill: "SSH & access" bullets. |
| 2 | firewall | BLOCKED (fail-closed by design) | No NetworkPolicy in k8s/staging/ (verified in all 5 manifests). `staging-deploy-preflight.py` requires default-deny [Ingress,Egress], no rules, rejects broad CIDR. KUBERNETES-STAGING-PLAN.md §1: policy withheld until CNI/DB/DNS/webhook egress known. Needs owner input #9. |
| 3 | services | BLOCKED (not deployable) | Services exist repo-side: arima-api ClusterIP 80→10000 (api.yaml:101-118), API Deployment 2 replicas (api.yaml:25), outbox-worker Deployment 1 replica health 10001 (outbox-worker.yaml:13), pod security + probes match preflight. BUT kustomization.yaml images are zero-digest placeholders (kustomization.yaml:8-12) and api.yaml uses mutable `:staging` tag (api.yaml:53-54) → preflight rejects both. No Secrets created (referenced by name only). Needs real GHCR digests + owner secrets + NetworkPolicy. |
| 4 | timers | BLOCKED | No host/systemd, so no systemd timers for backups/retention. Backup *strategy* defined (production-runbook.md §5: RPO ≤15min/RTO ≤4h, daily+weekly, 35d/12m restore points) but timer + drill are phase-7 items. Needs backup destination (#8) + host (#10). |
| 5 | backup_restore_test | BLOCKED | No hosted backup job or restore drill; CI recovery smoke is fixture-level only. Needs WAL archiving to backup destination + tested PITR restore on staging PostgreSQL + documented procedure with timings. Needs #8. |
| 6 | staging_reachable | BLOCKED | No cluster reachable from sandbox; no KUBE_CONFIG_STAGING / STAGING_KUBE_CONTEXT (#1-#2). Staging is ClusterIP-only, no Ingress (no public surface). Cannot kubectl apply / rollout / probe staging. |

All six checks are blocked on owner-supplied infrastructure/credentials. None were faked or claimed as executed.

## Repo-side provisioning assets — ready (verified by inspection)

- `docs/operations/production-runbook.md` — phase-6 runbook, staging-only scope; production cutover excluded by ADR-011 / owner-gated G7
- `docs/operations/pre-deployment-runbook.md` — schema rollout (§2), staging requirements table (§5), Alembic head `0036_ai_least_privilege`
- `docs/operations/KUBERNETES-STAGING-PLAN.md` — topology (§1), artifacts (§2), required inputs (§3), config contract (§4: `arima-api-secrets`, `arima-outbox-worker-secrets`), build/publish/deploy (§5), deploy sequence (§6), gates (§7), rollback (§8), operator commands (§10)
- `docs/operations/outbox-worker.md` — outbox contract, `arima_outbox_worker` least-privilege principal, runtime config, retry/recovery, dead-letter requeue
- `k8s/staging/namespace.yaml` — Namespace `arima-staging`, restricted Pod Security labels
- `k8s/staging/kustomization.yaml` — resource composition (zero-digest placeholders — intentionally non-deployable)
- `k8s/staging/api.yaml` — API Deployment, ClusterIP Service, PDB, health probes, restricted pod security
- `k8s/staging/outbox-worker.yaml` — outbox-worker Deployment (1 replica)
- `k8s/staging/worker-config.yaml` — worker non-secret tuning (lease 60s, max in-flight 8, health port 10001)
- `scripts/operations/staging-deploy-preflight.py` — fail-closed preflight (digests, security, probes, NetworkPolicy)
- `tests/test_staging_deploy_preflight.py` — 12 preflight regression tests (valid pass; zero digest / mutable tag / missing NetworkPolicy / broad CIDR / bad probe all rejected)
- `scripts/db/bootstrap-roles.sql`, `grant-runtime-privileges.sql`, `verify-runtime-security.sql` — DB role/bootstrap/grant/verify contracts
- `.github/workflows/kubernetes-staging-manifest-validation.yml` — render + kubeconform + preflight + gated deploy (`deploy=true confirm=arima-staging`)
- `.github/workflows/release.yml`, `reusable-container-publish.yml` — tag-driven digest-pinned image publication

## Open findings carried forward from phase 6 (P6-1..P6-8)

P6-1 major — no secret scanning in CI / no working pre-commit backstop  
P6-2 major — no HSTS and no staging proxy-level security headers  
P6-3 major — staging cannot deploy: default-deny NetworkPolicy absent (phase-7 firewall item)  
P6-4 major — no external uptime check, alert destination or on-call runbook  
P6-5 major — backup strategy specified but unimplemented (phase-7 backup_restore_test item)  
P6-6 minor — exact-head qualification not re-verified at current HEAD  
P6-7 minor — pre-deployment-runbook.md corrections uncommitted (needs owner review + commit via PR)  
P6-8 minor — v0.1.0 tag push blocked server-side (GH013)

## Next phase inputs (owner)

1. The 11 blocked-state.log owner inputs: KUBE_CONFIG_STAGING, STAGING_KUBE_CONTEXT, staging PostgreSQL with separate runtime/worker/migrator roles (non-super, NOBYPASSRLS), staging OIDC issuer, approved HTTPS webhook receiver, secret delivery mechanism, alert destination, backup/restore destination, default-deny NetworkPolicy, staging VM/host, dedicated ed25519 SSH keypair.
2. Add CI secret-scan job (gitleaks-style) and enforce as a required check (P6-1).
3. Decide staging ingress/TLS layer; add HSTS + security headers there, exclude /metrics (P6-2).
4. Define backup job + restore drill destination before staging sign-off (P6-5).
5. Review and commit `docs/operations/production-runbook.md` and `pre-deployment-runbook.md` corrections via a normal PR (P6-7).

## Critical constraints preserved verbatim (AGENTS.md non-negotiables + owner gates)

- No production deployment and no release publication. The v0.1.0 tag push is owner-gated and currently blocked server-side (GH013; GitHub Support ticket is the only path).
- G6 sign-off and G7 cutover are owner-owned; do not attempt them.
- Staging secrets, cluster credentials, kubeconfig, and DB URLs must NEVER enter chat, logs, or the repo.
- Financial/inventory writes are tenant-scoped, permission-checked, idempotent, audited in one transaction; posted journals, stock movements, audit records immutable.
- Tenant context transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent with pooled connections.
- Outbox delivery at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`; worker signs short-lived HS256 JWT in `X-Arima-Delivery-Token`; max in-flight defaults to 8 (1–32), lease defaults to 60s (min 30s) and must exceed the 10s HTTP timeout.
- Money and quantities use exact `NUMERIC` end-to-end — never float for ledger/stock.
- SHA-256 hex digests zero-padded 64-char lowercase (`{:02x}` per byte).

## Artifacts
- `.ship/logs/7-provision/blocked-state.log` — pre-existing blocked-state documentation (2026-12-23)
- `.ship/logs/7-provision/provision-inspection.log` — generated this phase: static inspection evidence for all 6 gate checks with file:line anchors
- `.ship/artifacts/7-provision.md` — this file (generated)
- `.ship/handoffs/7-provision.yml` — handoff (generated)

## Verification (evidence)
- Static inspection of `k8s/staging/*` (zero-digest placeholders, no NetworkPolicy, ClusterIP-only services, pod security + probes match preflight) — `.ship/logs/7-provision/provision-inspection.log`
- `scripts/operations/staging-deploy-preflight.py` fail-closed logic read in full: rejects zero digests, mutable tags, missing default-deny NetworkPolicy, broad CIDR; requires Namespace `arima-staging` with restricted labels — `.ship/logs/7-provision/provision-inspection.log`
- `tests/test_staging_deploy_preflight.py` asserts checked-in template keeps zero digests and no NetworkPolicy (intentionally non-deployable) — `.ship/logs/7-provision/provision-inspection.log`
- No CI run, cluster, database, or local execution performed in this phase (no command tool in sandbox; no external infrastructure reachable) — consistent with phase 6 practice

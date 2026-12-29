# DevOps audit — ARIMA

> Historical audit snapshot — retained for traceability only. Per AGENTS.md, it does not override current source documents and does not qualify any commit newer than the HEAD cited inside.
## Summary: 1 critical · 3 major · 5 minor

Static review at HEAD `02ce193e` (main == origin/main). No containers, tests, clusters, network calls, or live databases were executed in this sandbox; every finding is anchored to repo files and a reproducible condition. Unchanged/verified controls are not restated.

---

### [CRITICAL] PostgreSQL has no scheduled backup and no proven restore drill against real data
- Area: backup / recovery
- Location: `docs/operations/production-runbook.md:62,85-91`; `scripts/qualification/postgres-recovery-smoke.sh:1-80`; `docs/operations/KUBERNETES-STAGING-PLAN.md:62-68,115,126`
- Gap: Only a backup *strategy* is documented (PITR/RPO ≤ 15 min / RTO ≤ 4 h target, staging snapshot prose). No scheduled backup automation exists (no CronJob, systemd timer, or workflow), no restore script/runbook command, and no recorded restore evidence against real data. The only executable check is `postgres-recovery-smoke.sh`, a fixture-level pg_dump/pg_restore smoke that is disabled unless `ARIMA_ENABLE_RECOVERY_SMOKE=1` and refuses any database not on loopback named `arima_ci|arima_rust_test|arima_dev` (lines 4-5, 45-48); it never touches a hosted/staging database.
- Repro/condition: Confirm there is no backup CronJob/timer/workflow and no restore script in the repo; the only restore test runs against a disposable CI database, not against staging or production data.
- Consequence: The PostgreSQL data tier under this pipeline has no scheduled backup and no proven restore. Any data-loss incident (volume/disk loss, corruption, destructive migration) would be unrecoverable without improvised provider-console heroics; the documented RPO/RTO is unverifiable. This is explicitly open gap #5 (runbook:91) and phase-7/provision work — it blocks cutover.
- Fix: Implement scheduled database backups (managed PITR + offsite encrypted copy, or a Kubernetes CronJob/operator writing offsite backups with separate keys), add a restore script and a documented, rehearsed restore drill (restored DB, `alembic current` == head, RLS/ACL checks, measured RTO) as a gate before operations sign-off and any data-bearing staging/production deployment.

---

### [MAJOR] No server-side secret scanning in CI; the client-side gitleaks hook is not installed
- Area: security / CI
- Location: `.pre-commit-config.yaml:1-14`; `.github/workflows/` (no gitleaks/trufflehog/secret-scan job); `docs/operations/production-runbook.md:23,87`; `AGENTS.md` (CI/git discipline: no `.git/hooks/pre-commit` installed)
- Gap: No gitleaks/trufflehog or equivalent secret scan runs in any CI workflow (grep over `.github/workflows/*` returns nothing). The local `.pre-commit-config.yaml` configures gitleaks v8.30.1 but references a CI workflow template that does not exist in this repository, and the hook is not installed (no `.git/hooks/pre-commit`), so it can be bypassed with `--no-verify` and is not enforced server-side.
- Repro/condition: Commit a credential (database password, webhook secret, OIDC client secret) to any branch and push; no CI job scans the diff or history.
- Consequence: A committed credential would reach `main`, persist in history, and could be baked into published GHCR images; detection happens only after external abuse, forcing rotation and history rewrite. Runbook lists this as open gap #1 / highest-priority security gap.
- Fix: Add a required gitleaks (or trufflehog) CI job scanning commits/history on push/PR and main, gated by branch protection; install the local pre-commit hook so gitleaks scans staged diffs at commit time; or enable GitHub native secret scanning + push protection and record its exact settings in the runbook.

---

### [MAJOR] No external uptime check, alert delivery, or on-call runbook
- Area: monitoring / alerting
- Location: `docs/operations/production-runbook.md:63,90`; `docs/operations/KUBERNETES-STAGING-PLAN.md:66, §7 Operations gate`; `k8s/staging/api.yaml:68-87`; `k8s/staging/outbox-worker.yaml:43-62`
- Gap: `/health/live`, `/health/startup`, `/health/ready` and the worker `/health/live|ready` exist and are probed by Kubernetes, but there is no external uptime check, no alert destination/channel, no scrape/alert rules for `/metrics` or worker metrics (outbox pending age, dead letters, lease expiry), and no on-call/escalation runbook. `/metrics` is correctly internal-only (ClusterIP, no Ingress), but alerting/scrape configuration is a listed staging prerequisite, not implemented. Open gap #4 (runbook:90).
- Repro/condition: Stop the staging API or database; no external check fires an alert to a real channel (there is no channel configured).
- Consequence: An API/DB/worker outage or growing outbox backlog is discovered by users or a later manual check, not by an alert firing to a real channel; MTTR is unbounded and on-call ownership is undefined; staging cannot pass the Operations gate.
- Fix: Add external uptime checks on `/health/live` + `/health/ready` (and key URLs) from outside the cluster, wire alert rules for health, DB readiness, outbox pending age/dead letters, and worker readiness to a named real channel (PagerDuty/Slack/email) with an on-call rotation, and document the on-call runbook. Keep `/metrics` excluded from any future ingress.

---

### [MAJOR] No default-deny NetworkPolicy manifest exists; staging is not deployable
- Area: deployment / network
- Location: `k8s/staging/` (no NetworkPolicy file; confirmed by `tests/test_staging_deploy_preflight.py:226-236`); `scripts/operations/staging-deploy-preflight.py:153-190,216-280`; `docs/operations/production-runbook.md:56,89`; `docs/operations/KUBERNETES-STAGING-PLAN.md:1`; `.github/workflows/kubernetes-staging-manifest-validation.yml:345-348`
- Gap: No default-deny NetworkPolicy manifest exists in `k8s/staging/`. The preflight requires a default-deny policy selecting all pods with `policyTypes: [Ingress, Egress]` and no rules, and rejects broad CIDRs (`0.0.0.0/0`, `::/0`). The deploy job also refuses to apply if no NetworkPolicy exists in the namespace. Until an operator supplies an approved policy plus narrow API/worker/DNS/database/webhook exceptions, staging workloads would have unrestricted pod-to-pod communication and cannot be deployed.
- Repro/condition: `kubectl kustomize k8s/staging` and grep for `kind: NetworkPolicy` returns nothing; `staging-deploy-preflight.py` on any rendered set without a default-deny policy exits 1 with "default-deny policy ... is required".
- Consequence: Staging is not deployable today (documented blocker, open gap #3), and the default-deny requirement that would bound blast radius is unimplemented; any future deploy without it exposes all pods to unrestricted intra-namespace traffic.
- Fix: Author a default-deny NetworkPolicy (and narrow exceptions for API→PostgreSQL, API→OIDC/JWKS, worker→webhook receiver, DNS) in `k8s/staging/`, add it to `kustomization.yaml`, and validate with `staging-deploy-preflight.py --network-policies-only` plus the CI live-policy check. Document the CNI/DB destination/port/DNS decisions the policy depends on.

---

### [MINOR] `ARIMA_DB_AI_URL` is not wired; AI tools fall back to the `arima_runtime` pool
- Area: environment/config / least privilege
- Location: `.devcontainer/compose.yaml:17-45,64-92` (sets `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but never `ARIMA_DB_AI_URL`); `k8s/staging/api.yaml:59-67` (no AI URL); `docs/operations/KUBERNETES-STAGING-PLAN.md:62,73-76` (staging secret contract lists only `RUST_DATABASE_URL`); `scripts/dev-env-setup.sh:67` (generated `.env` AI URL uses host `127.0.0.1`, not container `db:5432`); `docs/operations/environment-variables.md:35`
- Gap: The dedicated `arima_ai` role and password are provisioned locally, but `ARIMA_DB_AI_URL` is never forwarded to the API containers in Compose or mounted into the staging API deployment, so AI tool execution falls back to the main `arima_runtime` pool instead of the suppliers-SELECT-only `arima_ai` role. The generated local AI URL also points at `127.0.0.1` (host) rather than the Compose service `db:5432`.
- Repro/condition: Start the staging API or `bash scripts/arima-rust.sh up` without `ARIMA_DB_AI_URL`; `ARIMA_DB_AI_URL` is absent from the API process environment in both Compose and staging.
- Consequence: AI agent tool execution (where wired) runs with the broader runtime role's privileges rather than the least-privilege `arima_ai` role in every environment; the least-privilege boundary introduced in migration `0036_ai_least_privilege` is not exercised outside tests.
- Fix: Add `ARIMA_DB_AI_URL: "postgres://${ARIMA_DB_AI_USER}:${ARIMA_DB_AI_PASSWORD}@db:5432/${ARIMA_DB_NAME}"` to both Compose app services (and to the generated `.env` using `db:5432`), add the `arima_ai` role/grants and `ARIMA_DB_AI_URL` to the staging `arima-api-secrets`/`api.yaml`, and document it in plan §4.

---

### [MINOR] `dev-env-setup.sh` hardcodes Docker despite documented Podman auto-detection
- Area: local dev / runtime auto-detection
- Location: `scripts/dev-env-setup.sh:168-171,187-197` (hardcodes `docker compose`; existing-volume guard at :33 inspects only Docker volumes) vs `scripts/arima-rust.sh:38-71` (auto-detects docker then podman via `ARIMA_CONTAINER_RUNTIME`) and `docs/operations/environment-variables.md:57`
- Gap: `dev-env-setup.sh` unconditionally requires `docker`/`docker compose` and has no Podman branch or `ARIMA_CONTAINER_RUNTIME` support, contradicting the project's stated auto-detection implemented in `arima-rust.sh`.
- Repro/condition: On a Podman-only host, `scripts/dev-env-setup.sh` fails at line 168 ("Docker Engine is required") even though `scripts/arima-rust.sh` would select Podman.
- Consequence: A Podman user cannot run `scripts/dev-env-setup.sh` directly; inconsistent local-dev experience between `arima-rust.sh` (multi-runtime) and `dev-env-setup.sh` (Docker-only); a pre-existing Podman PostgreSQL volume could be missed by the existing-volume credential guard.
- Fix: Reuse the runtime resolution from `arima-rust.sh` (auto-detect docker then podman, honor `ARIMA_CONTAINER_RUNTIME=docker|podman`) for the volume guard and `compose` invocation in `dev-env-setup.sh`.

---

### [MINOR] `ARIMA_OIDC_CLIENT_ID` is not set in staging ConfigMap or local Compose
- Area: environment/config / auth
- Location: `k8s/staging/api.yaml:7-13` (ConfigMap sets ISSUER/JWKS/AUDIENCE/TENANT_CLAIM but not CLIENT_ID); `.devcontainer/compose.yaml:35-38` (no CLIENT_ID); `scripts/dev-env-setup.sh:68-76` (generator does not emit it); `docs/operations/environment-variables.md:39`
- Gap: `ARIMA_OIDC_CLIENT_ID` is not set in the staging API ConfigMap, local Compose, or the generated `.env`, so `GET /app/config.json` returns `client_id: null` and the browser Authorization Code + PKCE sign-in buttons stay hidden (paste-token fallback only).
- Repro/condition: Inspect the staging API ConfigMap or a running local Compose app service; `ARIMA_OIDC_CLIENT_ID` is absent, so `/app/config.json` serves `client_id: null`.
- Consequence: Browser OIDC sign-in cannot be validated end-to-end in staging/local; the configured issuer/audience are exercised but the client_id half of the browser flow is not, so authenticated browser acceptance is degraded.
- Fix: Add the public (non-secret) `ARIMA_OIDC_CLIENT_ID` to the staging API ConfigMap, local Compose app services, and the generated `.env` (empty entry); register the `{origin}/app/` redirect URI with the provider.

---

### [MINOR] Base k8s manifests use a mutable `:staging` tag with `IfNotPresent`
- Area: deployment / image caching
- Location: `k8s/staging/api.yaml:53-54`; `k8s/staging/outbox-worker.yaml:37-38` (image `...:staging`, `imagePullPolicy: IfNotPresent`)
- Gap: The base Deployment manifests use the mutable `:staging` tag with `IfNotPresent`. The gated deploy path overrides these via kustomization `images` digest pinning (`kustomization.yaml:9-12`, zero-digest placeholders replaced at deploy time), but direct `kubectl apply -f k8s/staging/api.yaml`/`outbox-worker.yaml` would use a mutable tag; with `IfNotPresent`, a cached stale image is served silently and an uncached pull resolves `:staging` non-deterministically, bypassing digest-pinned preflight/rollback guarantees.
- Repro/condition: `kubectl apply -f k8s/staging/api.yaml` (outside kustomize) uses `image: ...:staging` with `IfNotPresent`; an already-cached `:staging` image would not be refreshed on redeploy.
- Consequence: Out-of-band manual applies risk running stale or non-deterministic image versions, bypassing the digest-pinned preflight and rollback guarantees.
- Fix: Document that base manifests must only be applied through kustomize/the gated deploy (digest-pinned), and either drop `imagePullPolicy: IfNotPresent` for the mutable `staging` tag (use `Always`) or align base references to immutable digests.

---

### [MINOR] Deploy runbook preflight always fails; full preflight not run on the pinned render
- Area: deploy / runbook correctness
- Location: `docs/operations/KUBERNETES-STAGING-PLAN.md:170-182` (§10); `scripts/operations/staging-deploy-preflight.py:259-270` (requires `Namespace/arima-staging`); `.github/workflows/kubernetes-staging-manifest-validation.yml:145,362,376,436-465,502`
- Gap: The §10 manual procedure removes `namespace.yaml` from the temp `kustomization.yaml` (:175) then runs `staging-deploy-preflight.py` (:180), which unconditionally requires a `Namespace/arima-staging` document — so it always fails with `Namespace/arima-staging is missing`. The CI deploy job does the same namespace removal (:376), runs preflight only in "template must fail" mode (:145) and `--network-policies-only` against live policies (:362), but never runs full `validate_documents` on the pinned render that is actually applied (:502); it only checks allowed kinds and digest strings (:460-465).
- Repro/condition: Follow the documented §10 commands exactly; preflight exits 1 with `Namespace/arima-staging is missing`.
- Consequence: The documented manual/recovery deploy path always fails its own validator, pushing operators to skip validation; full preflight coverage of the applied pinned render is weaker than the docs claim, so a render/ConfigMap/probe regression could reach `kubectl apply` uncaught by full preflight.
- Fix: Keep `namespace.yaml` in the preflight input set and strip it only for the apply set (or add an apply-set mode), update §10 accordingly, and invoke full `staging-deploy-preflight.py` on the pinned rendered manifest inside the deploy job before `kubectl apply`.

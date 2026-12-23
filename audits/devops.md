# DevOps audit — arima

## Summary: 1 critical · 6 major · 5 minor

Static review at HEAD `81c4ea6` (local `main`; delivery delta `origin/main..HEAD` plus surrounding deploy/CI/config/runbook context). No containers, tests, clusters or network calls were executed. Unmerged `feat/supabase-db-tls-wiring` artifacts (migration revs 0037–0039, `secret-scan.yml`, idempotency-prune CronJob, `configure-github-environments.sh`) are not in HEAD and were not credited as present.

Verified controls (not findings): Alembic head `0036_ai_least_privilege`; deploy workflow fails closed on missing kubeconfig/context/confirm, rejects prod-like contexts and cluster-wide identities, validates live default-deny NetworkPolicy, pins digests, rolls back to recorded revisions; checked-in template intentionally fails preflight; worker health port/probes match (`outbox-worker.rs:470-473`, `outbox-worker.yaml:14`).

---

### [CRITICAL] Authoritative PostgreSQL has no scheduled backup job and no proven restore drill
- Area: backup
- Location: `docs/operations/production-runbook.md:62,85-91`; `scripts/qualification/postgres-recovery-smoke.sh:4-7,45-48`
- Gap: Only a backup *strategy* is written down (PITR/RPO/RTO target and staging snapshot prose at `KUBERNETES-STAGING-PLAN.md:115,126`). There is no scheduled backup automation (no CronJob, systemd timer or workflow), no restore script/runbook command and no recorded restore evidence. The only executable check is a CI fixture dump/restore smoke that is disabled unless `ARIMA_ENABLE_RECOVERY_SMOKE=1` and refuses any database not on loopback named `arima_ci|arima_rust_test|arima_dev` (lines 4-5, 45-48); it never touches a hosted/staging database.
- Consequence: In an incident (volume/disk loss, corrupted database, destructive migration), the financial source of truth cannot be restored without improvised provider-console heroics; the documented RPO ≤ 15 min / RTO ≤ 4 h is unverifiable. This is explicitly listed as open gap #5 (line 91), but the runbook gives no command or drill to close it before any staging/production deployment.
- Fix: Provision the scheduled backup (managed PITR + offsite copy, or a Kubernetes CronJob/operator job writing encrypted offsite backups with separate keys); add a restore script and a documented, rehearsed restore drill with captured evidence (restored DB, `alembic current` matches head, RLS/ACL checks, measured RTO) as a gate before the operations sign-off.

### [MAJOR] Staging deploy overwrites the operator-owned ConfigMap with placeholder OIDC issuer
- Area: deploy / auth configuration
- Location: `k8s/staging/api.yaml:9-13`; `.github/workflows/kubernetes-staging-manifest-validation.yml:364-376,412-435,497-502`; `docs/operations/KUBERNETES-STAGING-PLAN.md:113`
- Gap: The plan tells operators to create/verify the `arima-api-config` ConfigMap out-of-band (§6 step 3), but the deploy job copies `k8s/staging` (which includes the ConfigMap in `api.yaml`), pins image digests, injects `ARIMA_BUILD_REVISION`, and runs `kubectl apply -k` on the whole copy (line 502). The applied ConfigMap therefore resets `ARIMA_OIDC_ISSUER`/`ARIMA_OIDC_JWKS_URL` to `https://staging-identity.example.invalid/auth/v1` and audience to `authenticated` (api.yaml:9-13) on every deploy, overwriting the operator's real staging issuer. It also omits `ARIMA_OIDC_CLIENT_ID`, so `/app/config.json` returns a null client_id and the web Sign-in buttons stay hidden.
- Repro/condition: Dispatch `kubernetes-staging-manifest-validation.yml` with `deploy=true` on `main`. The smoke test (lines 520-534) only asserts `/health/live`, `/health/ready` and anonymous `/api/v1/me` → 401, all of which pass with the placeholder issuer, so the job is green while every real staging token is rejected.
- Consequence: Post-deploy staging API rejects all valid tokens (issuer/audience mismatch, every protected route 401); a prior manual ConfigMap fix is silently reverted by the next deploy; staging cannot be used for authenticated acceptance testing.
- Fix: Stop applying the operator ConfigMap from CI (exclude `arima-api-config` from the applied kustomization, or fail closed if the live ConfigMap is absent/mismatched with an expected issuer supplied via pipeline variable); reject `.invalid` placeholder values in the deploy job; add a post-deploy smoke assertion against the live ConfigMap or a real token, and wire `ARIMA_OIDC_CLIENT_ID` into the staging config contract if browser sign-in is expected.

### [MAJOR] `ARIMA_DB_AI_URL` is not wired in staging or local Compose; AI tools fall back to the `arima_runtime` pool
- Area: deploy / environment hygiene / least privilege
- Location: `k8s/staging/api.yaml:59-67`; `docs/operations/KUBERNETES-STAGING-PLAN.md:62,73-76`; `.devcontainer/compose.yaml:17-45,64-92`; `scripts/dev-env-setup.sh:67`; `rust-api/src/main.rs:300-311`; `rust-api/src/ai_tools.rs:169-211`; `docs/operations/environment-variables.md:35`
- Gap: Migration `0036_ai_least_privilege`, `environment-variables.md:35` and `.env.example:24-27` define a separate `arima_ai` role and `ARIMA_DB_AI_URL`. Staging's Secret/config contract lists only `RUST_DATABASE_URL` and no AI role, and `api.yaml` mounts no `ARIMA_DB_AI_URL`. Local Compose forwards `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but not `ARIMA_DB_AI_URL`, and the generated URL in `.devcontainer/.env` uses host `127.0.0.1` (dev-env-setup.sh:67), not container `db:5432`, so neither environment ever sets the variable for the API process.
- Repro/condition: Start the staging API (or `bash scripts/arima-rust.sh up`) without `ARIMA_DB_AI_URL`. `main.rs:300-311` leaves `state.ai_database = None`; `ai_tools.rs:173-211` then executes the `suppliers` tool on the main application pool.
- Consequence: AI tool execution runs as `arima_runtime` (broad DML privileges) instead of the suppliers-SELECT-only `arima_ai` role in every deployed environment; the least-privilege boundary introduced in 0036 is never exercised outside tests, and a future AI-tool regression would silently have runtime-level reach.
- Fix: Add the `arima_ai` role/grants as a staging prerequisite, add `ARIMA_DB_AI_URL` to `arima-api-secrets` and `api.yaml` env, and document it in plan §4; add `ARIMA_DB_AI_URL: "postgres://${ARIMA_DB_AI_USER}:${ARIMA_DB_AI_PASSWORD}@db:5432/${ARIMA_DB_NAME}"` to both Compose app services; consider failing startup when `ARIMA_DB_AI_URL` is absent outside local mode instead of silently using the runtime pool.

### [MAJOR] No external uptime check, alert delivery or on-call runbook
- Area: monitoring / alerting
- Location: `docs/operations/production-runbook.md:63,90`
- Gap: Only Kubernetes liveness/readiness probes exist (`k8s/staging/api.yaml:68-87`, `outbox-worker.yaml`). There is no uptime check hitting `/health/live` and `/health/ready` from outside the cluster, no alert destination/channel, no scrape/alert rules for `/metrics` or worker metrics (outbox age, dead letters, lease expiry), and no on-call/escalation runbook. This is recorded as open gap #4 (line 90).
- Consequence: An API/DB/worker outage or growing outbox backlog is discovered by users or a later manual check; the rubric's "an alert that actually fires to a real channel" is unmet, and incident response depends on whoever happens to look.
- Fix: Add an external uptime check on `/health/live` + `/health/ready`, wire alert rules for health, DB readiness, outbox pending age/dead letters and worker readiness to a named real channel, and document on-call ownership/escalation in the runbook.

### [MAJOR] No server-side secret scanning in CI; the client-side gitleaks hook is not installed
- Area: security / CI
- Location: `docs/operations/production-runbook.md:23,87`; `.pre-commit-config.yaml:1-14`; `.github/workflows/` (no gitleaks/secret-scan job)
- Gap: `.pre-commit-config.yaml` configures gitleaks client-side and references a CI workflow template that does not exist in this repository; no workflow runs gitleaks or an equivalent (grep over `.github/workflows` for gitleaks/trufflehog/secret-scan returns nothing), and `AGENTS.md` confirms no `.git/hooks/pre-commit` is installed. This is recorded as open gap #1 (line 87).
- Repro/condition: Commit a credential to any branch and push; no CI job scans the diff or history.
- Consequence: Live keys/tokens can land in git history and logs undetected; detection happens only after external abuse, forcing rotation and history rewrite.
- Fix: Add a required gitleaks CI job on push/PR (and history scan), or enable GitHub native secret scanning + push protection with its settings recorded in the runbook; install the local hook for contributors.

### [MAJOR] `dependency-security.yml` fails on the documented `RUSTSEC-2026-0459` exception
- Area: CI / supply-chain gate
- Location: `.github/workflows/dependency-security.yml:67-71,104-108`; `deny.toml:5-9`; `.github/workflows/security-scans.yml:56-59`; `.github/security-exceptions.md:29-40`; `rust-api/Cargo.lock:1009`
- Gap: `security-scans.yml` applies `cargo-audit audit --file rust-api/Cargo.lock --ignore RUSTSEC-2026-0459` per the exception record, but `dependency-security.yml:71` runs `cargo audit --file rust-api/Cargo.lock` with no ignore, and `deny.toml:7` sets `ignore = []` for `cargo deny check advisories` (`dependency-security.yml:108`). `libsqlite3-sys` 0.30.1 is present in `Cargo.lock` (line 1009, optional `sqlx-sqlite` edge), and the exception record explicitly says the advisory is still reported by default. `production-runbook.md:26` nevertheless marks "Security scans wired" done citing this workflow.
- Repro/condition: Open a PR touching `rust-api/Cargo.lock`, `Cargo.toml` or `deny.toml`, or let the Monday 06:17 schedule run: `cargo audit` exits nonzero on RUSTSEC-2026-0459 and `cargo deny` reports the same advisory.
- Consequence: The dependency-security workflow is permanently red/noisy (or silently ignored), which hides genuinely new advisories; the exception policy in `.github/security-exceptions.md` describes a control that is only half-applied.
- Fix: Apply the same `--ignore RUSTSEC-2026-0459` (with expiry comment) to the `dependency-security.yml` cargo-audit step and add a documented `RUSTSEC-2026-0459` entry to `deny.toml [advisories] ignore` with a reason/expiry, or upgrade/remove the dependency and delete the exception; keep one documented source of truth.

### [MAJOR] Manual staging deploy sequence cannot pass its own preflight, and the deploy job never runs full preflight on the pinned render
- Area: deploy / runbook correctness
- Location: `docs/operations/KUBERNETES-STAGING-PLAN.md:170-182`; `scripts/operations/staging-deploy-preflight.py:259-270`; `.github/workflows/kubernetes-staging-manifest-validation.yml:145,362,376,436-465`
- Gap: The §10 manual procedure copies `k8s/staging`, deletes `namespace.yaml` from `kustomization.yaml` (line 175), renders, then runs `staging-deploy-preflight.py` (line 180). The preflight unconditionally requires a `Namespace/arima-staging` document with `restricted` pod-security labels (`staging-deploy-preflight.py:259-270`), so it always fails with `Namespace/arima-staging is missing` once `namespace.yaml` is removed. The CI deploy job does the same namespace removal (line 376) and only runs preflight in "template must fail" mode (line 145) and `--network-policies-only` against live policies (line 362); the pinned render that is actually applied (lines 436-465) is checked for allowed kinds and digest strings but never passed through full `validate_documents`.
- Repro/condition: Follow the documented §10 commands exactly; preflight exits 1 with `Namespace/arima-staging is missing`. In CI, a change to the pinned render/ConfigMap that violates probe/security invariants (outside the template-render path) would not be caught by full preflight before `kubectl apply` at line 502.
- Consequence: The documented manual/recovery deploy path always fails, pushing operators to skip the validator; the deploy job's full preflight coverage is weaker than the docs claim (`AGENTS.md` / plan §5-§6).
- Fix: Keep `namespace.yaml` in the temp copy for preflight and strip it only for the apply set (or add a `--allow-missing-namespace` / apply-set flag), update §10 accordingly, and invoke full `staging-deploy-preflight.py` on the pinned rendered manifest inside the deploy job before `kubectl apply`.

---

### [MINOR] `.env.example` header points at the wrong file path/command
- Area: environment hygiene
- Location: `.env.example:1-2`; `scripts/dev-env-setup.sh:6,78`
- Condition: Following the comment ("Run ./scripts/dev-env-setup.sh to generate .env") will not create a `./.env`; the script writes `.devcontainer/.env` (mode 0600) and only migrates a legacy `.env` if one already exists.
- Fix: Update the comment to reference `.devcontainer/.env` / `bash scripts/arima-rust.sh up`.

### [MINOR] `dev-env-setup.sh` hardcodes Docker despite documented Podman auto-detection
- Area: environment hygiene
- Location: `scripts/dev-env-setup.sh:33,168-170,187-197`; `AGENTS.md` (local stack section); `docs/operations/environment-variables.md:57`; `scripts/arima-rust.sh:38-71`
- Condition: On a Podman-only host, `scripts/arima-rust.sh:38-71` selects Podman, but a direct `scripts/dev-env-setup.sh` run fails at line 168 ("Docker Engine is required") and the existing-volume guard at line 33 only inspects Docker volumes, so a Podman `arima-postgres-data` volume can be missed before generating new credentials.
- Fix: Reuse the runtime resolution from `arima-rust.sh` (or honor `ARIMA_CONTAINER_RUNTIME`) for the volume guard and `compose` invocation.

### [MINOR] `ARIMA_OIDC_CLIENT_ID` is neither forwarded by Compose nor generated into `.devcontainer/.env`
- Area: environment wiring
- Location: `.devcontainer/compose.yaml:17-45,64-92`; `scripts/dev-env-setup.sh:68-76`; `.env.example:35-38`; `docs/operations/environment-variables.md:39`
- Condition: Set `ARIMA_OIDC_CLIENT_ID` in `.devcontainer/.env`; it is documented in `.env.example` and consumed by `/app/config.json`, but Compose does not pass it into app-1/app-2 and the generator does not emit it, so the browser preview always serves `client_id: null` and hides Sign in buttons locally.
- Fix: Add `ARIMA_OIDC_CLIENT_ID: ${ARIMA_OIDC_CLIENT_ID:-}` to both app services and an empty entry in the generated env file.

### [MINOR] Security scan workflow passes OCI build args that no Dockerfile consumes
- Area: CI / metadata hygiene
- Location: `.github/workflows/security-scans.yml:84-93`; `rust-api/Dockerfile`; `Dockerfile.outbox-worker`
- Condition: Both `docker build` invocations pass `--build-arg OCI_VERSION/OCI_REVISION/OCI_CREATED`, but neither Dockerfile declares matching `ARG`/`LABEL`s (grep across both Dockerfiles returns no matches), so the args are ignored (BuildKit warnings only).
- Fix: Remove the unused build args, or declare `ARG OCI_*` + `LABEL org.opencontainers.image.*` in the Dockerfiles so the scan image carries the metadata.

### [MINOR] Release manifest/release notes claim `provenance=mode=max`, but publish workflow uses `provenance: true` (defaults to `mode=min`)
- Area: release / metadata accuracy
- Location: `.github/workflows/release.yml:170-173,212`; `.github/workflows/reusable-container-publish.yml:188,208`
- Condition: The reusable publisher sets `provenance: true`; BuildKit's default provenance level for `true` is `mode=min`, while the release manifest records `"provenance": "docker/build-push-action provenance=mode=max"` and release notes repeat `mode=max`.
- Fix: Set `provenance: mode=max` in the publish steps (recommended for the qualification claims) or correct the manifest/release notes to match `mode=min`.

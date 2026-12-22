# DevOps audit — ARIMA Operations Platform
## Summary: 2 critical · 3 major · 3 minor

---

### [CRITICAL] Main branch protection and ruleset enforcement disabled
- **Area**: CI/CD / security
- **Location**: AGENTS.md:121-122; `docs/operations/production-runbook.md:23-24`; GitHub repository settings (not in repo)
- **Gap**: The `main` branch is unprotected and the ruleset enforcement is disabled. Per AGENTS.md: "Main ruleset `enforcement=disabled`, `main` unprotected." The secret-scan workflow (`.github/workflows/secret-scan.yml`) is drafted but "not yet verified green on GitHub nor enforced as a required status check."
- **Consequence**: Any push to `main` bypasses all required checks (Rust qualification, secret scanning, security scans). A compromised credential or broken migration could be merged without review. The `trusted-gate` job only runs on non-PR events from `main`/`arima`/tags, but if `main` is unprotected, malicious or accidental pushes reach it directly.
- **Fix**: Repository administrator must enable branch protection on `main` and `arima` requiring: `Rust compile and release build`, `Rust and PostgreSQL qualification`, `secret-scan`, `hadolint`, `dependency-security`, `security-scans`, and the three Supabase qualification workflows as required status checks. Enable ruleset enforcement. Verify the secret-scan workflow passes on a test PR before enforcing.

---

### [CRITICAL] No default-deny NetworkPolicy for staging — deployment blocked by design
- **Area**: security / network
- **Location**: `k8s/staging/` (no NetworkPolicy file); `scripts/operations/staging-deploy-preflight.py:216-227`; `docs/operations/production-runbook.md:56, 91`
- **Gap**: The staging deploy preflight explicitly requires a default-deny NetworkPolicy selecting all pods with `policyTypes: [Ingress, Egress]` and no rules, plus narrow exceptions for DNS, database, and approved webhook egress. This NetworkPolicy does not exist in `k8s/staging/`. The preflight fails closed, so staging cannot deploy until the owner supplies it.
- **Consequence**: Staging deployment is permanently blocked. Even if all other phase-7 owner inputs are provided (kubeconfig, PostgreSQL, OIDC, webhook, secrets, alert destination, backup destination), the deployment will fail at the preflight check. Pods would have unrestricted egress (including to cloud metadata endpoint 169.254.169.254) and unrestricted ingress.
- **Fix**: Create `k8s/staging/networkpolicy.yaml` with a default-deny policy and explicit allow rules for: (1) DNS (UDP/TCP 53), (2) PostgreSQL egress to the staging database CIDR/port, (3) HTTPS egress to the approved webhook receiver, (4) intra-namespace communication between API and worker if needed. Validate with `python3 scripts/operations/staging-deploy-preflight.py <rendered.yaml>`.

---

### [MAJOR] No hosted backup job or restore drill — backup strategy exists only on paper
- **Area**: backup / operations
- **Location**: `docs/operations/production-runbook.md:62-63`; `scripts/qualification/postgres-recovery-smoke.sh`; `docs/operations/KUBERNETES-STAGING-PLAN.md` (referenced)
- **Gap**: The production runbook documents a detailed backup strategy (continuous WAL archiving, PITR, RPO ≤15 min, RTO ≤4 h, daily incremental + weekly full, offsite copy, 35 daily + 12 monthly restore points, separate backup keys). However, the runbook explicitly states: "The scheduled timer and the real restore drill are phase-7/provision items." The CI recovery smoke (`postgres-recovery-smoke.sh`) only tests against a local loopback database (`arima_ci`, `arima_rust_test`, or `arima_dev`) and refuses hosted URLs.
- **Consequence**: If the staging or production database suffers data loss or corruption, there is no automated backup to restore from and no validated restore procedure. The documented RPO/RTO targets are aspirational. A disaster would require manual `pg_dump`/`pg_restore` from an unknown state.
- **Fix**: Implement the backup timer (e.g., `pgBackRest`, `wal-g`, or cloud provider managed backup) targeting the documented schedule. Create a restore drill runbook and execute it quarterly against a disposable database. Record the restore time and verify data integrity (Alembic head, RLS policies, indexes). Add the backup destination as a required phase-7 owner input.

---

### [MAJOR] No external uptime monitoring, alerting, or on-call runbook
- **Area**: monitoring / alerting
- **Location**: `docs/operations/production-runbook.md:65, 92`; `docs/architecture/ERP-IMPLEMENTATION-ROADMAP.md` (referenced as open item)
- **Gap**: Kubernetes liveness/readiness probes exist and are validated by the deploy preflight, but there is no external uptime check (e.g., Pingdom, UptimeRobot, Cloudflare, Grafana Cloud), no alert destination (Telegram, email, PagerDuty), and no on-call runbook. The production runbook records this as "gap / owner" — the owner must supply the provider and channel.
- **Consequence**: If the API or worker becomes unhealthy (crash loop, OOM, database connectivity loss, deadlock), no one is notified until a user reports it. The staging deployment records a successful rollout but provides no ongoing visibility.
- **Fix**: Configure an external uptime monitor against `/health/live` and `/health/ready` (both API and worker). Wire alerts to a real channel (Telegram bot, email, PagerDuty). Document the on-call escalation runbook: who acknowledges, how to check logs, how to roll back, when to page.

---

### [MAJOR] Secret-scan CI job not verified green nor enforced as required check
- **Area**: CI/CD / security
- **Location**: `.github/workflows/secret-scan.yml`; `docs/operations/production-runbook.md:23`; `.pre-commit-config.yaml` (gitleaks v8.30.1)
- **Gap**: The secret-scan workflow runs gitleaks v8.30.1 on full history for PRs/pushes to `arima`/`main`/`feat/supabase-db-tls-wiring`. However, the production runbook notes: "Not yet verified green on GitHub nor enforced as a required status check; local gitleaks binary SIGILLs on this host and no local hook is installed, so `--no-verify` still bypasses the client hook."
- **Consequence**: Secrets committed to the repository (even in history) would not block merges. The client-side pre-commit hook is not installed (`.git/hooks/pre-commit` absent), so developers can bypass it with `--no-verify`. A leaked database URL, API key, or token could reach `main` undetected.
- **Fix**: Run the secret-scan workflow on a test PR to verify it passes. Add `secret-scan` as a required status check in branch protection/rulesets. Install the pre-commit hook locally (`pre-commit install`) or document that CI is the enforcement layer.

---

### [MINOR] Hadolint runs with `no-fail: true` — Dockerfile linting is advisory only
- **Area**: CI/CD / container security
- **Location**: `.github/workflows/hadolint.yml:41`
- **Gap**: The Hadolint workflow uploads SARIF results to GitHub but does not fail the build (`no-fail: true`). Dockerfile best-practice violations (e.g., missing `USER`, unpinned base images, `apt-get update` without cleanup) are reported but not gated.
- **Consequence**: A Dockerfile regression (e.g., accidentally switching to `latest` tag, running as root) would not block CI. The runtime security validation in `arima-core-qualification.yml` (lines 444-459) catches non-root and some issues, but Hadolint catches a broader class of problems earlier.
- **Fix**: Remove `no-fail: true` once the current Dockerfiles pass Hadolint cleanly. If there are intentional suppressions, document them in `.hadolint.yaml`.

---

### [MINOR] Staging Kustomization uses hardcoded repository owner in image references
- **Area**: Kubernetes / deploy
- **Location**: `k8s/staging/kustomization.yaml:10-13`
- **Gap**: The `images` section hardcodes `ghcr.io/nyeinpyaesone-ui/arima/...`. The deploy workflow rewrites this at render time (`sed -i "s|ghcr.io/nyeinpyaesone-ui/arima/|ghcr.io/${REPOSITORY}/|g"`), but the checked-in manifests are not fork-friendly. A fork would need to manually edit the kustomization or the rewrite would produce an invalid GHCR path.
- **Consequence**: Forks or repository renames require manual manifest updates. The rewrite logic in the deploy job is a moving part that could diverge from the checked-in state.
- **Fix**: Use a Kustomize `commonAnnotations` or variable substitution approach, or document that forks must update the kustomization. Alternatively, use a placeholder like `ghcr.io/OWNER/REPO/...` and substitute both owner and repo at render time.

---

### [MINOR] Idempotency pruning CronJob assumes single tenant and uses outbox worker image
- **Area**: Kubernetes / operations
- **Location**: `k8s/staging/idempotency-prune-cronjob.yaml:31, 43-65`
- **Gap**: The CronJob uses the outbox worker image (`arima-outbox-worker`) which includes `psql`, but the pruning script hardcodes a single tenant via `current_setting('app.tenant_id')`. The comment acknowledges: "In production, iterate over tenants from a dedicated config or query. For staging with single tenant, use the configured tenant_id." The ServiceAccount `arima-maintenance` has only pod/log read permissions, not database permissions (those come from the worker's DB role via the secret).
- **Consequence**: In a multi-tenant staging or production environment, the CronJob would only prune keys for whatever tenant context the connection pooler sets (likely the first tenant). Other tenants' idempotency keys would never be pruned, violating the ≥30-day retention policy.
- **Fix**: Update the CronJob to iterate over active tenants (query `SELECT id FROM tenants WHERE is_active`). Either: (a) build a dedicated maintenance image with a pruning script that loops tenants, or (b) use a sidecar/initContainer approach. Ensure the `arima-maintenance` role (or a new DB role) has `EXECUTE` on `arima_prune_idempotency_keys` and `arima_prune_idempotency_keys_dry_run` for all tenants.

---

## Additional Observations (Not Findings)

**Strengths:**
- All GitHub Actions workflows use pinned action SHAs (supply chain security)
- Multi-stage Docker builds with non-root users, read-only root fs, dropped capabilities
- Supabase CA cert baked into images; hosted DB URLs require `sslmode=verify-full&sslrootcert`
- Alembic migration lineage with full downgrade/upgrade testing in CI
- Separate DB roles (runtime, migrator, outbox worker, AI, AI read) all `NOBYPASSRLS`, non-superuser
- Image publishing uses Buildx with SBOM and provenance attestations; no `:latest` tags
- Staging deploy pins immutable digests, validates with preflight, records prior revisions for rollback
- Comprehensive environment variable contract documentation
- Idempotency key retention with audit trail and operator-only pruning
- Outbox dead-letter replay with dry-run, idempotency tokens, and audit logging

**Phase-7 Blockers (Owner Inputs Required):**
Per `docs/operations/production-runbook.md:79-82` and `.ship/state.yml`, staging deployment cannot proceed until the owner provides:
1. `KUBE_CONFIG_STAGING` secret (base64 kubeconfig)
2. `STAGING_KUBE_CONTEXT` variable (must not contain "prod")
3. Staging PostgreSQL with separate runtime/worker/migrator roles
4. Staging OIDC issuer + client config
5. Approved HTTPS webhook receiver endpoint
6. Secret delivery mechanism (never in chat/logs/repo)
7. Alert destination (Telegram/email/PagerDuty)
8. Backup/restore destination (S3/GCS/volume snapshot)
9. Default-deny NetworkPolicy for `arima-staging` namespace

No code changes can unblock these; they are infrastructure/operational decisions.

---

*Audit based on repository state at commit `0a76b33` (phase 4 QA context pack `.ship/context/2bd72b84433c/4-qa.yml`). Reviewed: all `.github/workflows/*.yml`, `Dockerfile*`, `k8s/staging/*.yaml`, `docs/operations/*.md`, `scripts/qualification/*.sh`, `scripts/operations/*.py`, `.gitleaks.toml`, `deny.toml`, `AGENTS.md`.*
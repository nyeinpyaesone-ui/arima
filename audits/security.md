# Security audit — ARIMA ERP Platform (QA Phase)

## Summary: 0 critical · 4 major · 5 minor

---

### [MAJOR] Secret-scan CI job not enforced as required check
- **Where**: `.github/workflows/secret-scan.yml`; branch protection/ruleset settings (not in repo)
- **Weakness**: The gitleaks workflow runs on PR/push but is not verified green on GitHub nor marked as a required status check in branch protection or rulesets. The local pre-commit hook (gitleaks v8.30.1 in `.pre-commit-config.yaml`) is not installed by default and is bypassable with `--no-verify`.
- **Attack path**: A contributor (or compromised account) pushes a commit containing a live secret (DB password, API key, JWT signing key) to `main` or `arima`. Without an enforced required check, the merge proceeds and the secret reaches the hosted environment. The secret-scan workflow would only report it post-facto.
- **Fix**: Repository administrator must (1) run the workflow once to confirm it passes on current history, (2) add `secret-scan` as a required status check in the branch protection ruleset for `main` and `arima`, and (3) document the enforcement in `docs/operations/github-actions.md`. The local hook should be installed via `pre-commit install` in onboarding docs.

---

### [MAJOR] No HSTS or proxy-level security headers for staging
- **Where**: `k8s/staging/` (no ingress manifest); `nginx/default.conf` (dev-only)
- **Weakness**: Security headers (`X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`) exist only in the local development nginx config. HSTS is absent everywhere. Staging has no ingress layer, so no headers are applied to any external traffic if an ingress is added later without explicit header configuration.
- **Attack path**: If staging is exposed via an ingress without these headers, pages could be framed (clickjacking), MIME-sniffed, or leak referrer information. Absent HSTS allows SSL-stripping on first visit.
- **Fix**: When the staging ingress is defined (owner-supplied), it must set: `Strict-Transport-Security: max-age=31536000; includeSubDomains; preload`, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`. Add a CI check (e.g., in `staging-deploy-preflight.py`) that validates the rendered ingress manifest contains these headers.

---

### [MAJOR] No default-deny NetworkPolicy for staging namespace
- **Where**: `k8s/staging/` (missing NetworkPolicy resource); `scripts/operations/staging-deploy-preflight.py` (fails closed without it)
- **Weakness**: The staging namespace has no `NetworkPolicy` resources. The deploy preflight script rejects deployment if a default-deny policy is absent, but the policy itself is not committed — it is an owner-supplied prerequisite.
- **Attack path**: If the preflight is bypassed or a manual `kubectl apply` is used, pods in `arima-staging` would have unrestricted egress to the internet, the cloud metadata endpoint (169.254.169.254), the database, and other namespaces. A compromised container could exfiltrate data, scan the VPC, or reach IMDS for instance credentials.
- **Fix**: Owner must supply a `NetworkPolicy` manifest implementing default-deny ingress/egress with narrow exceptions for: (a) API → database (TCP 5432), (b) outbox worker → database (TCP 5432), (c) API/worker → approved webhook endpoint (HTTPS, specific host/port), (d) DNS (UDP 53), (e) intra-namespace API ↔ worker communication if needed. Commit this manifest to `k8s/staging/network-policy.yaml` and update the kustomization.

---

### [MAJOR] CronJob image uses placeholder digest (supply-chain risk if deployed)
- **Where**: `k8s/staging/idempotency-prune-cronjob.yaml:31`
- **Weakness**: The `arima-idempotency-prune` CronJob references `ghcr.io/nyeinpyaesone-ui/arima/arima-outbox-worker@sha256:0000000000000000000000000000000000000000000000000000000000000000` — a zero digest placeholder. If deployed without substitution, Kubernetes will either fail to pull or (if a tag `sha256:000...` exists maliciously) pull an unintended image.
- **Attack path**: An attacker who can push to the registry with a crafted digest (or if the placeholder is interpreted as a tag) could cause the CronJob to run arbitrary code with the `arima-maintenance` ServiceAccount's permissions (pod/log read, job/cronjob create).
- **Fix**: The kustomization (`k8s/staging/kustomization.yaml`) already declares image digests for the API and worker images. Extend it to include the CronJob image, or render the CronJob manifest at deploy time with the actual published digest (as the deploy workflow does for `api.yaml` and `outbox-worker.yaml`). Remove the hardcoded zero digest from the checked-in CronJob.

---

### [MINOR] Gitleaks allowlist overly broad (SHA256/hex strings)
- **Where**: `.gitleaks.toml:28-35`
- **Weakness**: The allowlist regexes `'''(?i)\b[0-9a-f]{64}\b'''` and `'''(?i)sha256:[0-9a-f]{64}'''` match *any* 64-character hex string or SHA256-prefixed hash in the repo. This includes legitimate hashes (context packs, OpenAPI digests, test fixtures) but would also suppress a real 64-char hex-encoded secret (e.g., a 256-bit API key, an AES-256 key, or a SHA256-hashed password) if committed.
- **Attack path**: A developer accidentally commits a 64-char hex API key (e.g., `a1b2c3d4...`). Gitleaks treats it as a false positive and allows the commit. The secret reaches CI logs and the container image.
- **Fix**: Narrow the allowlist to specific file patterns (already partially done via `paths`) and remove the generic 64-char hex regex. Keep only the `sha256:` prefix pattern and explicit file exemptions. Add a comment that any 64-char hex secret *must* be rotated immediately if committed.

---

### [MINOR] Webhook secret minimum length only, no entropy enforcement
- **Where**: `rust-api/src/bin/outbox-worker.rs:144-147`
- **Weakness**: `ARIMA_OUTBOX_WEBHOOK_SECRET` is validated only for length (>=32 chars). A low-entropy secret like `aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa` passes. The secret is used as an HS256 signing key for delivery tokens; weak keys reduce JWT forgery resistance.
- **Attack path**: If an operator sets a weak secret, an attacker who observes a delivery token (or guesses the secret) could forge `X-Arima-Delivery-Token` headers and replay or inject events to the webhook receiver. The receiver deduplicates on `Idempotency-Key`/`X-Arima-Event-Id`, but a forged token with a new event ID could bypass deduplication if the receiver trusts the token signature.
- **Fix**: Add an entropy check (e.g., reject secrets with <3 bits/char estimated entropy, or require mixed case/digits/symbols). Document in `docs/operations/outbox-worker.md` that the secret must be generated via a CSPRNG (e.g., `openssl rand -base64 32`).

---

### [MINOR] AI read role boundary relies on manual REVOKE after each migration
- **Where**: `migrations/versions/0039_ai_read_role_least_privilege.py:53-58`; `scripts/db/grant-runtime-privileges.sql:61-68`
- **Weakness**: The `arima_ai_read` role receives column-limited `SELECT` on `suppliers` only. The migration is conditional (only grants if the role exists). However, *future* migrations that create new tenant-owned tables will default-grant `SELECT` to `PUBLIC` (via the migrator's `ALTER DEFAULT PRIVILEGES`), which the `ai_read` role inherits unless `grant-runtime-privileges.sql` is run *after every schema change* to re-apply the `REVOKE ALL` on the AI roles.
- **Attack path**: A new migration adds table `financial_forecasts` (tenant-owned). The migrator's default privileges grant `SELECT` to `runtime` and `PUBLIC`. The `ai_read` role (which has `NOINHERIT` but still receives `PUBLIC` grants directly) can now `SELECT` from `financial_forecasts` until `grant-runtime-privileges.sql` is re-run. The verification script `verify-runtime-security.sql` would catch this in CI, but a manual migration applied without re-granting would leave a window of exposure.
- **Fix**: (1) Ensure `grant-runtime-privileges.sql` is documented as mandatory post-migration (already in `pre-deployment-runbook.md`). (2) Consider adding a `pg_event_trigger` on `CREATE TABLE` that auto-revokes from `ai_user`/`ai_read_user` on new tenant tables, or move the AI roles to a separate schema with no default privileges. (3) The catch-all test in `verify-runtime-security.sql:1066-1125` is a good safety net — keep it.

---

### [MINOR] Test-only `ARIMA_TEST_ALLOW_HTTP` permits HTTP issuers in test code paths
- **Where**: `rust-api/src/auth.rs:171-176`, `140-141` (test helpers)
- **Weakness**: The `trusted_issuer_url` function allows `http://127.0.0.1:*` issuers *only* when `ARIMA_TEST_ALLOW_HTTP=1` is set. This env var is set in test helpers (`signed_test_oidc_token`, line 105) and never in production code. However, if a test binary is accidentally run against a production database (e.g., via `cargo test --features integration` with prod env), the HTTP issuer check would pass.
- **Attack path**: Unlikely in practice (test binaries not deployed), but if a test artifact were executed in prod with a malicious local HTTP server, it could accept tokens from an untrusted issuer.
- **Fix**: Add a compile-time guard: `#[cfg(test)]` on the `ARIMA_TEST_ALLOW_HTTP` branch, or make `trusted_issuer_url` a `const fn` that rejects HTTP unconditionally in non-test builds. The current `cfg!(test)` check is runtime-evaluated and depends on the crate type.

---

### [MINOR] Idempotency pruning CronJob sets tenant context via `current_setting` without validation
- **Where**: `k8s/staging/idempotency-prune-cronjob.yaml:43-49`, `57-63`
- **Weakness**: The CronJob runs `psql` with `current_setting('app.tenant_id')::uuid` but does not explicitly `SET` the tenant ID. It relies on the connection pooler or ambient session state. In a multi-tenant staging environment, this would prune only the tenant associated with the pooled connection (or fail if unset).
- **Attack path**: If the connection pooler does not set `app.tenant_id`, the query errors (caught by `ON_ERROR_STOP=1`). If it *does* but points to the wrong tenant (e.g., a shared pooler), the wrong tenant's idempotency keys are pruned, breaking replay protection for that tenant.
- **Fix**: Update the CronJob command to explicitly `SET LOCAL app.tenant_id = '<staging-tenant-uuid>'` before each `SELECT arima_prune_idempotency_keys(...)`. For multi-tenant staging, iterate over a configured tenant list or query `tenants` table.

---

### [MINOR] Missing external uptime monitoring and alerting
- **Where**: `docs/operations/production-runbook.md` gap #4; no uptime check configuration in repo
- **Weakness**: Kubernetes liveness/readiness probes exist (`/health/live`, `/health/ready`), but no external uptime check (e.g., pingdom, uptimerobot, Cloudflare Health Checks) or alert destination (Telegram, PagerDuty, email) is configured. The runbook records this as an owner gap.
- **Attack path**: A partial outage (e.g., API pods crash-looping but worker healthy, or ingress misconfiguration) would not trigger an alert. Detection relies on manual observation or user reports.
- **Fix**: Owner to provision an uptime check against `/health/ready` (or a dedicated public `/healthz` that proxies to ready) on the staging ingress, with alerts to the configured channel. Document the check URL and alert destination in `docs/operations/production-runbook.md`.

---

## Positives (defense-in-depth observed)

- **Least-privilege DB roles**: `bootstrap-roles.sql` creates all roles with `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`. The verification script asserts these attributes for runtime, worker, migrator, AI, and AI-read roles.
- **Forced RLS on all tenant tables**: `verify-runtime-security.sql` scans `pg_class` for any table with `tenant_id` column missing `relrowsecurity` or `relforcerowsecurity` and fails. Migration `0039` explicitly enables forced RLS on `suppliers`.
- **Column-limited grants for AI roles**: `arima_ai_read` and `arima_ai` receive `SELECT (id, code, name, is_active)` on `suppliers` only. Negative tests (`test-ai-read-role-boundary.sh`) verify denial of non-permitted columns, writes, cross-tenant access, and `SET ROLE` escalation.
- **SECURITY DEFINER functions with pinned search_path**: All operator functions (`arima_prune_idempotency_keys*`, `arima_outbox_dead_letter_*`, `arima_repair_stock_balances`, budget/cycle mediators) use `SECURITY DEFINER` with `SET search_path = pg_catalog, public` (or `pg_catalog, pg_temp`). Verification asserts `prosecdef` and `proconfig`.
- **Outbox worker webhook hardening**: URL validation rejects credentials, query params, fragments, and non-HTTPS (except loopback). Redirects disabled (`redirect::Policy::none()`). 10s timeout. Delivery token is short-lived HS256 JWT (5 min expiry) with payload SHA-256 binding.
- **Idempotency pruning audit trail**: Every dry-run and actual invocation recorded in `idempotency_prune_audit` with forced RLS. Runtime role revoked from audit table and prune functions.
- **Outbox dead-letter replay audit trail**: Every replay (dry-run, single, batch) recorded in `outbox_replay_audit` with `replay_token` for idempotency. Runtime/outbox-worker/AI roles revoked.
- **Token verification**: OIDC tokens validated for issuer, audience, signature (RS256/ES256 only), expiry, `iat` skew (<=30s future), and `tenant_id` claim (UUID, from `app_metadata` only — `user_metadata` rejected). JWKS fetching has 5s timeout, no redirects, origin validation, 30s refresh cooldown, 5min cache TTL.
- **MCP endpoint**: Read-only, single tool (`procurement.search_suppliers`), tenant/actor from verified token, permission-gated (`procurement.suppliers.read`), audit-logged, input validated (deny unknown fields, length limits).
- **Dependency scanning**: `cargo-audit` + `cargo-deny` on every PR/push + weekly; Trivy container scan on image changes; GitHub Dependency Review on PRs (fails on HIGH).
- **Secret scanning**: Gitleaks in CI (full history) + pre-commit hook (needs enforcement).

---

## Files reviewed (scope: changed files in QA context pack + security-critical supporting files)

- `migrations/versions/0037_idempotency_retention_audit.py`
- `migrations/versions/0038_outbox_dead_letter_replay.py`
- `migrations/versions/0039_ai_read_role_least_privilege.py`
- `rust-api/src/ai_agent.rs`
- `rust-api/src/ai_tools.rs`
- `rust-api/src/finance_reports.rs`
- `rust-api/src/mcp.rs`
- `rust-api/src/auth.rs`
- `rust-api/src/bin/outbox-worker.rs`
- `scripts/db/bootstrap-roles.sql`
- `scripts/db/grant-runtime-privileges.sql`
- `scripts/db/verify-runtime-security.sql`
- `scripts/qualification/test-ai-read-role-boundary.sh`
- `scripts/qualification/test-idempotency-retention.sh`
- `scripts/qualification/test-outbox-dead-letter-replay.sh`
- `tests/test_tenant_rls.py`
- `.gitleaks.toml`
- `.github/workflows/secret-scan.yml`
- `.github/workflows/dependency-security.yml`
- `.github/workflows/security-scans.yml`
- `k8s/staging/idempotency-prune-cronjob.yaml`
- `k8s/staging/kustomization.yaml`
- `docs/operations/production-runbook.md`
- `docs/operations/pre-deployment-runbook.md`
- `docs/integration/supabase-tenant-claim-hook.md`
- `docs/runbooks/supabase-rls-auto-enable.md`
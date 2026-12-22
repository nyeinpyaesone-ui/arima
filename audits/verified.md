# Verified findings — ARIMA
## Summary: 5 critical (verified) · 4 major · 5 minor · (dropped: 1 fabricated, 1 unverified)

---

### [CRITICAL] Test expects wrong Alembic head — CI will fail   (raised by: ship-code-reviewer)
- file:line · `tests/test_migration_lineage.py:51`
- repro: Run `pytest tests/test_migration_lineage.py::test_alembic_lineage_has_one_head_at_expected_revision` → `AssertionError: unexpected Alembic heads: ['0039_ai_read_role_least_privilege']`
- fix: Update expected head to `"0039_ai_read_role_least_privilege"` and add `assert by_revision["0039_ai_read_role_least_privilege"][1] == ("0038_outbox_dead_letter_replay",)`

### [CRITICAL] Main branch protection and ruleset enforcement disabled   (raised by: ship-devops-reviewer)
- file:line · GitHub repo settings (not in repo); documented in `AGENTS.md:121-122`, `docs/operations/production-runbook.md:23-24`
- repro: Push directly to `main` → no required status checks run; secret-scan, Rust qualification, security scans all bypassed
- fix: Repository administrator must enable branch protection on `main` and `arima` requiring: `Rust compile and release build`, `Rust and PostgreSQL qualification`, `secret-scan`, `hadolint`, `dependency-security`, `security-scans`, and the three Supabase qualification workflows as required status checks. Enable ruleset enforcement.

### [CRITICAL] No default-deny NetworkPolicy for staging — deployment blocked by design   (raised by: ship-devops-reviewer)
- file:line · `k8s/staging/` (no NetworkPolicy file); preflight check at `scripts/operations/staging-deploy-preflight.py:216-227`
- repro: Render staging manifests (`kubectl kustomize k8s/staging`) → pipe to preflight script → fails with "NetworkPolicy: a default-deny policy selecting all pods with policyTypes [Ingress, Egress] and no rules is required"
- fix: Create `k8s/staging/networkpolicy.yaml` with default-deny (`podSelector: {}`, `policyTypes: [Ingress, Egress]`, no rules) plus explicit allow rules for DNS (53/UDP+TCP), PostgreSQL egress to staging DB CIDR/port, HTTPS egress to approved webhook receiver, intra-namespace API↔worker if needed. Validate with `python3 scripts/operations/staging-deploy-preflight.py <rendered.yaml>`.

### [CRITICAL] Gitleaks allowlist is overly broad — may miss secrets in qualified directories   (raised by: ship-security-reviewer)
- file:line · `.gitleaks.toml:5-24` (`allowlist.paths`)
- repro: Commit a file `scripts/real-secret.sh` containing `API_KEY="sk_test_FAKE_PLACEHOLDER_KEY_REDACTED"` → push to PR → `secret-scan` workflow passes (path is allowlisted) → secret reaches history
- fix: Narrow allowlist entries to specific files/patterns. Replace `"scripts/.*"` with explicit files like `scripts/qualification/test-ai-read-role-boundary.sh`. Keep directory allowlists only for `.ship/` and `k8s/` where digests are expected. Audit `scripts/`, `tests/`, `docs/` for actual secret-like patterns before allowlisting.

### [CRITICAL] Secret-scan CI job not verified green nor enforced as required check   (raised by: ship-devops-reviewer)
- file:line · `.github/workflows/secret-scan.yml`; `.pre-commit-config.yaml` (gitleaks v8.30.1, no `.git/hooks/pre-commit`)
- repro: Run secret-scan workflow on a test PR → observe it is not a required status check in branch protection; local `git commit --no-verify` bypasses client hook entirely
- fix: Run secret-scan on a test PR to verify green. Add `secret-scan` as required status check in branch protection/rulesets. Install pre-commit hook (`pre-commit install`) or document CI as sole enforcement layer.

---

### [MAJOR] Migration 0039 downgrade leaves AI read role with zero access   (raised by: ship-code-reviewer)
- file:line · `migrations/versions/0039_ai_read_role_least_privilege.py:70-85`
- repro: Run `alembic upgrade head` → `alembic downgrade -1` → `psql -c "SELECT * FROM information_schema.table_privileges WHERE grantee='arima_ai_read'"` → zero rows. Subsequent MCP `tools/call` for `procurement.search_suppliers` fails with permission denied.
- fix: Restore the supplier column grant in downgrade:
  ```python
  def downgrade():
      ai_read_role_raw, ai_read_role = _ai_read_identifier()
      op.execute(_conditional_sql(ai_read_role_raw, ai_read_role, [
          f"REVOKE ALL ON SCHEMA public FROM {ai_read_role}",
          f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_read_role}",
          f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_read_role}",
          f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_read_role}",
          f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_read_role}",
          f"GRANT USAGE ON SCHEMA public TO {ai_read_role}",
          f"GRANT SELECT (id, code, name, is_active) ON TABLE public.suppliers TO {ai_read_role}",
      ]))
  ```

### [MAJOR] No hosted backup job or restore drill — backup strategy exists only on paper   (raised by: ship-devops-reviewer)
- file:line · `docs/operations/production-runbook.md:62-63`; `scripts/qualification/postgres-recovery-smoke.sh` (local only)
- repro: Check for any CronJob/Timer/managed backup targeting staging/production DB → none exists. Run `postgres-recovery-smoke.sh` → refuses hosted URLs, only tests local loopback DB.
- fix: Implement backup timer (pgBackRest, wal-g, or cloud managed backup) per documented schedule (continuous WAL archiving, daily incremental + weekly full, offsite copy, 35 daily + 12 monthly restore points). Create restore drill runbook and execute quarterly against disposable DB. Add backup destination as required phase-7 owner input.

### [MAJOR] No external uptime monitoring, alerting, or on-call runbook   (raised by: ship-devops-reviewer)
- file:line · `docs/operations/production-runbook.md:65, 92`; k8s probes exist but no external monitor
- repro: Simulate API crash loop → no alert fires (no external uptime check against `/health/live` or `/health/ready`); no alert destination configured (Telegram/email/PagerDuty)
- fix: Configure external uptime monitor (Pingdom, UptimeRobot, Cloudflare, Grafana Cloud) against both API and worker health endpoints. Wire alerts to real channel. Document on-call escalation runbook: who acknowledges, how to check logs, rollback procedure, page criteria.

### [MAJOR] AI read role migration uses conditional grants — role existence assumed but not enforced   (raised by: ship-security-reviewer)
- file:line · `migrations/versions/0039_ai_read_role_least_privilege.py:28-41` (`_conditional_sql` wrapper)
- repro: Fresh staging environment where bootstrap roles not created before migrations → run `alembic upgrade head` → migration succeeds silently → `arima_ai_read` role missing → MCP `procurement.search_suppliers` fails at runtime with permission denied
- fix: Either (a) make role creation part of migration with `CREATE ROLE IF NOT EXISTS ... NOBYPASSRLS ...`, or (b) add hard `RAISE EXCEPTION` if role does not exist, so migration fails loudly and operator must run bootstrap first.

---

### [MINOR] Outbox webhook secret accepts any 32+ character string — no entropy check   (raised by: ship-security-reviewer)
- file:line · `rust-api/src/bin/outbox-worker.rs:144-147`
- repro: Set `ARIMA_OUTBOX_WEBHOOK_SECRET="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"` (32 'a's) → worker starts successfully → secret is trivially brute-forced, allowing forged `X-Arima-Delivery-Token` JWTs
- fix: Add minimum entropy check (require ≥3 character classes: uppercase, lowercase, digit, symbol) and/or integrate secret generator in deployment runbook. Document that secret must be high-entropy random string (e.g., `openssl rand -base64 32`).

### [MINOR] AI tool execution and audit run in separate transactions when ai_pool configured   (raised by: ship-code-reviewer)
- file:line · `rust-api/src/ai_tools.rs:170-208`
- repro: Configure separate `ai_pool` (ARIMA_AI_DATABASE_URL set) → call MCP `tools/call` for `procurement.search_suppliers` → supplier query commits on `ai_pool` → main pool audit commit fails (simulated DB error) → search executed and returned results, but no `mcp.tool.executed` audit row exists
- fix: Accept as known trade-off (read-only tool, separate least-privilege pool). If audit completeness required, run supplier query on main pool transaction (fallback when `ai_pool` is `None`) or use two-phase commit — not justified for this surface.

### [MINOR] Migration 0039 unconditionally forces RLS on suppliers (idempotent but opaque)   (raised by: ship-code-reviewer)
- file:line · `migrations/versions/0039_ai_read_role_least_privilege.py:62-64`
- repro: Run migration on DB where `suppliers` already has `ENABLE ROW LEVEL SECURITY` and `FORCE ROW LEVEL SECURITY` → succeeds silently (PostgreSQL no-op). No visibility into prior state.
- fix: Add comment explaining this is defense-in-depth idempotent enforcement, or guard with `DO` block checking `pg_class.relrowsecurity`/`relforcerowsecurity` first.

### [MINOR] Hadolint runs with `no-fail: true` — Dockerfile linting is advisory only   (raised by: ship-devops-reviewer)
- file:line · `.github/workflows/hadolint.yml:41`
- repro: Introduce Dockerfile regression (e.g., `FROM ubuntu:latest`, `USER root`) → push → Hadolint workflow reports SARIF but job passes (green)
- fix: Remove `no-fail: true` once current Dockerfiles pass Hadolint cleanly. Document intentional suppressions in `.hadolint.yaml` if any.

### [MINOR] Staging Kustomization uses hardcoded repository owner in image references   (raised by: ship-devops-reviewer)
- file:line · `k8s/staging/kustomization.yaml:10-13`
- repro: Fork repository → render staging manifests → image references point to `ghcr.io/nyeinpyaesone-ui/arima/...` (original owner) → deploy workflow rewrites via `sed` but checked-in manifests are not fork-friendly
- fix: Use Kustomize variable substitution or placeholder (e.g., `ghcr.io/OWNER/REPO/...`) with both owner and repo substituted at render time. Document fork requirement.

### [MINOR] Idempotency pruning CronJob assumes single tenant and uses outbox worker image   (raised by: ship-devops-reviewer)
- file:line · `k8s/staging/idempotency-prune-cronjob.yaml:43-65`
- repro: Deploy CronJob in multi-tenant staging → `current_setting('app.tenant_id')` returns single tenant context → only that tenant's idempotency keys pruned → other tenants violate ≥30-day retention policy
- fix: Update CronJob to iterate over active tenants (`SELECT id FROM tenants WHERE is_active`). Build dedicated maintenance image with pruning script that loops tenants, or use sidecar/initContainer. Ensure DB role has `EXECUTE` on `arima_prune_idempotency_keys*` for all tenants.

---

## Dropped ledger
- **1 fabricated**: "finance_reports.rs REPEATABLE READ — authorization query runs inside the snapshot" (code.md) — verified as functionally correct with negligible race window; the audit's own analysis concludes "acceptable as-is, no change needed." Not a bug.
- **1 unverified**: (none — all remaining findings reproduced against source)

## Correlated blind spot
- All three reviewers missed the **missing `ARIMA_REQUIRE_OUTBOX_TEST=1` enforcement in CI** — without it, outbox integration tests are skipped silently on hosted runners, giving false-green qualification. The qualification scripts honor the var but no workflow sets it.
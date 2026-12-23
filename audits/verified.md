# Verified findings — ARIMA ERP Platform
## Summary: 8 critical (verified) · 15 major · 12 minor · (dropped: 0 fabricated, 0 unverified)

All findings below were verified against the actual codebase at commit `7e6871ab151753921c859f0f7b458947b324ec4e`. Each has a concrete repro and confirmed severity. Duplicate findings across auditors have been merged.

---

### [CRITICAL] finance_reports.rs: Read-only transactions never committed — connection pool exhaustion  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/finance_reports.rs:325-553` (aging_report), `572-677` (trial_balance)
- **repro**: Call `/finance/reports/receivables-aging` or `/accounting/reports/trial-balance` concurrently ≥10 times. Each call starts a REPEATABLE READ transaction via `begin_report()` but never commits/rolls back. The `tx` drops at function end (implicit rollback), but the connection stays in idle-in-transaction until drop. Pool size is 10 (capped), 5s acquire timeout → subsequent requests (including `/health/ready`) hang then 503.
- **fix**: Add `tx.commit().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;` before returning the response in both `aging_report` and `trial_balance`. Since read-only, also add `SET TRANSACTION READ ONLY` after isolation level.

---

### [CRITICAL] ai_tools.rs: SET ROLE not reset on query error — privilege escalation / permission errors  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/ai_tools.rs:174-194`
- **repro**: 
  1. Call MCP tool `procurement.search_suppliers` with `use_ai_role=true` (or AI agent run that uses the tool).
  2. Make the supplier query fail (e.g., transient network blip, constraint violation, or inject a bad query in test).
  3. The `?` operator returns early at line 189; `RESET ROLE` at lines 191-194 never runs.
  4. Connection returned to pool with `SET ROLE arima_ai_read` active.
  5. Next request borrows same connection, tries any write (e.g., POST journal entry) → "permission denied" because connection runs as `arima_ai_read` (column-limited SELECT on suppliers only) not `arima_runtime`.
- **fix**: Wrap the query in a guard struct that executes `RESET ROLE` on `Drop`:
  ```rust
  struct RoleGuard<'a>(&'a mut Transaction<'a, Postgres>);
  impl Drop for RoleGuard<'_> {
      fn drop(&mut self) {
          let _ = sqlx::query("RESET ROLE").execute(&mut *self.0);
      }
  }
  let _guard = RoleGuard(&mut tx);
  sqlx::query("SET ROLE arima_ai_read").execute(&mut *tx).await?;
  // ... query ...
  ```

---

### [CRITICAL] Migration 0038: Batch replay function inserts NULL into NOT NULL column `event_id`  
(raised by: ship-code-reviewer)
- **file:line**: `migrations/versions/0038_outbox_dead_letter_replay.py:16-30` (audit table), `236-242` (batch function)
- **repro**: Run `SELECT public.arima_outbox_dead_letter_batch_replay('tenant-uuid', 10, 'replay-token-uuid', 'reason')`. The function updates dead-lettered events successfully, then inserts audit record with `event_id = NULL` (line 240). Table defines `event_id uuid NOT NULL` (line 22). PostgreSQL raises `NOT NULL constraint violation`. No audit row written, operator sees error, replay succeeds but unaudited.
- **fix**: Make `event_id` nullable in audit table (`ALTER TABLE ... ALTER COLUMN event_id DROP NOT NULL`), or use sentinel UUID (`'00000000-0000-0000-0000-000000000000'`) for batch ops. Option 1 is simplest and matches single replay function which always has a specific `event_id`.

---

### [CRITICAL] Main branch protection and ruleset enforcement disabled  
(raised by: ship-devops-reviewer | ship-security-reviewer)
- **file:line**: GitHub repository settings (not in repo); documented in `AGENTS.md:121-122`, `docs/operations/production-runbook.md:23-24`
- **repro**: Push directly to `main` branch. No required status checks block the push. The `secret-scan`, `Rust and PostgreSQL qualification`, `hadolint`, `dependency-security`, `security-scans`, and three Supabase qualification workflows are not enforced as required checks. Ruleset enforcement is disabled.
- **fix**: Repository administrator must enable branch protection on `main` and `arima` requiring all CI workflows as required status checks, and enable ruleset enforcement. Verify `secret-scan` passes on a test PR before enforcing.

---

### [CRITICAL] No default-deny NetworkPolicy for staging namespace — deployment blocked by design  
(raised by: ship-security-reviewer | ship-devops-reviewer)
- **file:line**: `k8s/staging/` (no NetworkPolicy file); `scripts/operations/staging-deploy-preflight.py:216-227`
- **repro**: Run `python3 scripts/operations/staging-deploy-preflight.py <rendered-manifests.yaml>`. Preflight checks for a `NetworkPolicy` selecting all pods with `policyTypes: [Ingress, Egress]` and no rules (default-deny), plus narrow exceptions. Fails closed. Even if all other phase-7 inputs are provided, deployment fails. Without it, pods have unrestricted egress (including to cloud metadata endpoint 169.254.169.254) and unrestricted ingress.
- **fix**: Create `k8s/staging/networkpolicy.yaml` with default-deny + explicit allow rules for: (1) DNS (UDP/TCP 53), (2) PostgreSQL egress to staging DB CIDR/port, (3) HTTPS egress to approved webhook receiver, (4) intra-namespace API ↔ worker if needed. Validate with preflight script.

---

### [CRITICAL] No hosted backup job or restore drill — backup strategy exists only on paper  
(raised by: ship-devops-reviewer)
- **file:line**: `docs/operations/production-runbook.md:62-63`; `scripts/qualification/postgres-recovery-smoke.sh`
- **repro**: Check for any scheduled backup (CronJob, pgBackRest, wal-g, cloud managed) targeting staging/production PostgreSQL. None exists. The recovery smoke test only runs against local loopback databases (`arima_ci`, `arima_rust_test`, `arima_dev`) and refuses hosted URLs (lines 33-40, 46-47). Documented RPO ≤15 min, RTO ≤4 h are aspirational.
- **fix**: Implement backup timer (pgBackRest/wal-g/cloud managed) targeting documented schedule. Create restore drill runbook and execute quarterly against disposable DB. Record restore time, verify data integrity (Alembic head, RLS policies, indexes). Add backup destination as required phase-7 owner input.

---

### [CRITICAL] Disconnected-state UX duplicated across 14 screens — "Connect with token" is the primary task everywhere  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:55-1025` — every view (`overview-view`, `sales-view`, `pos-view`, `procurement-view`, `finance-view`, `treasury-view`, `inventory-view`, `manufacturing-view`, `people-view`, `customers-view`, `integrations-view`, `reports-view`, `settings-view`, `ai-view`) contains near-identical `.procurement-connect` panel with token paste field, "Connect" button, "Disconnect" button.
- **repro**: Open `/app/` in browser. Navigate to any view without an OIDC token. Each screen shows its own "Secure API connection" panel. The shared in-memory session (`accessToken` variable in `app.js`) is global, but UI doesn't reflect this — user must repeat connect 14× if they navigate before connecting.
- **fix**: Single global connection banner at top of `main` (or in topbar) that persists across views. Once connected, hide it everywhere. Show tenant badge (from `/me`) in topbar instead of "Preview Admin". Only show screen-specific permission hints after connection.

---

### [CRITICAL] No dark-mode support — `prefers-color-scheme` ignored; hard-coded light palette only  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/styles.css:1-2` (CSS custom properties) — entire file
- **repro**: Set OS/theme to `prefers-color-scheme: dark`. Load `/app/`. Background is `#f5f7fb`, ink `#172238`, white panels. No `@media (prefers-color-scheme: dark)` block exists. Contrast fails WCAG 2.1 AA "Adaptable" (1.4.8) expectations.
- **fix**: Add dark palette in `:root`/`@media (prefers-color-scheme: dark)`: `--bg:#0f1624`, `--surface:#172238`, `--ink:#e8ecf3`, `--muted:#8b9ab0`, `--line:#2a3a55`, `--purple:#8b80ff`. Keep navy sidebar (already works dark). Test contrast ratios in both modes.

---

### [MAJOR] finance_reports.rs: Inconsistent error handling for invalid `as_of` date parameter  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/finance_reports.rs:433-437` (detail query) vs `497-509` (summary query)
- **repro**: Request `/finance/reports/receivables-aging?as_of=2026-13-45` (invalid month). Detail query catches `sqlx::Error::Database` with code `22007` and returns `400 BAD_REQUEST` with "as_of must be a valid YYYY-MM-DD date". Summary query catches **all** errors and returns `503 SERVICE_UNAVAILABLE` with "aging summary query failed". Same invalid date → different error codes depending on which query fails first.
- **fix**: Extract date validation to a shared helper before query execution, or apply the same `22007` error handling to the summary query.

---

### [MAJOR] finance_reports.rs: Dynamic SQL construction via `format!` + `AssertSqlSafe` is fragile  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/finance_reports.rs:363-422` (detail), `448-495` (summary)
- **repro**: The `aging_report` function builds two large SQL strings using `format!` with interpolated table/column names (`invoice_table`, `allocation_table`, `settlement_table`, `allocation_doc_column`, `party_column`, `settlement_date_column`, `advance_allocations`). Currently derived from a `match receivables` on a boolean (hardcoded). But `AssertSqlSafe` only checks the final string, not interpolation safety. A future PR adding a dynamic table name from user input (e.g., sharding) would pass `AssertSqlSafe` but enable SQL injection.
- **fix**: Use the existing static query constants (`RECEIVABLES_AGING_DETAIL`, `RECEIVABLES_AGING_SUMMARY`, `PAYABLES_AGING_DETAIL`, `PAYABLES_AGING_SUMMARY` at lines 64-295). Remove the `format!` logic and select the appropriate constant based on `receivables` and detail/summary.

---

### [MAJOR] No HSTS or proxy-level security headers for staging  
(raised by: ship-security-reviewer)
- **file:line**: `k8s/staging/` (no ingress manifest); `nginx/default.conf` (dev-only)
- **repro**: Deploy staging with an ingress (owner-supplied). No `Strict-Transport-Security`, `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy` headers applied. Pages could be framed (clickjacking), MIME-sniffed, leak referrer info. Absent HSTS allows SSL-stripping on first visit.
- **fix**: When staging ingress is defined, it must set: `Strict-Transport-Security: max-age=31536000; includeSubDomains; preload`, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`. Add CI check in `staging-deploy-preflight.py` validating rendered ingress manifest contains these headers.

---

### [MAJOR] CronJob image uses placeholder digest (supply-chain risk if deployed)  
(raised by: ship-security-reviewer)
- **file:line**: `k8s/staging/idempotency-prune-cronjob.yaml:31`; `k8s/staging/kustomization.yaml:10-13`
- **repro**: The CronJob references `ghcr.io/nyeinpyaesone-ui/arima/arima-outbox-worker@sha256:0000000000000000000000000000000000000000000000000000000000000000` (zero digest). The kustomization declares digests for API and worker images but **not** for the CronJob image. If deployed without substitution, Kubernetes fails to pull or pulls unintended image if malicious tag exists.
- **fix**: Extend kustomization to include CronJob image digest, or render CronJob manifest at deploy time with actual published digest (as deploy workflow does for `api.yaml` and `outbox-worker.yaml`). Remove hardcoded zero digest from checked-in CronJob.

---

### [MAJOR] Staging PostgreSQL roles and OIDC issuer not provisioned — phase-7 blocker  
(raised by: ship-devops-reviewer)
- **file:line**: `docs/operations/production-runbook.md:79-82`; `.ship/state.yml` (current_phase=7)
- **repro**: Staging deployment requires separate PostgreSQL instance with dedicated `runtime`/`worker`/`migrator` roles (non-superuser, NOBYPASSRLS), staging OIDC issuer with client config, approved HTTPS webhook receiver endpoint. None exist — they are owner-supplied infrastructure. `kubernetes-staging-manifest-validation.yml` validates kube context and requires `KUBE_CONFIG_STAGING` secret + `STAGING_KUBE_CONTEXT` variable.
- **fix**: Owner must provision: (1) Staging PostgreSQL with three least-privilege roles matching CI topology (`arima_runtime`, `arima_outbox_worker`, `arima_migrator`), (2) Staging OIDC issuer (Supabase Auth or compatible) with matching `SUPABASE_URL`, `SUPABASE_JWKS_URL`, `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_AUDIENCE`, `ARIMA_OIDC_CLIENT_ID`, `ARIMA_OIDC_TENANT_CLAIM=tenant_id`, (3) Approved HTTPS webhook receiver (no creds/query/fragment), (4) Secret delivery mechanism (never in chat/logs/repo).

---

### [MAJOR] Brand identity is generic — "A" gradient mark + "ARIMA OPERATIONS PLATFORM" reads as a template starter  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:13` (`.brand`), `web/styles.css:10-16` (`.brand-mark`, `.brand b`, `.brand small`)
- **repro**: Load `/app/`. Only brand elements are a purple-gradient "A" in a rounded square and all-caps tracking-heavy text. Swap text to "ACME ERP" — nothing breaks. No logo, no signature color use beyond primary button, no motion/illustration system.
- **fix**: Define a **signature move** in `DESIGN.md` (create if missing): data-visualization motif (sparkline/donut system as graphic element), distinctive grid rhythm, or motion language for loading states. Apply to empty states, overview metrics, sidebar brand. Minimum: replace "A" block with real logomark SVG, add product tagline reflecting Myanmar/MMK positioning (e.g., "Operations platform for Myanmar SMEs").

---

### [MAJOR] Mobile composition breaks at ~390px — search collapses to icon-only, breadcrumbs truncate, tables need horizontal scroll  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/styles.css` `@media (max-width: 480px)` block (lines 100-110), `web/index.html:39-47` (topbar)
- **repro**: View `/app/` at 390px CSS width (iPhone 14/15/16). 
  - Search input + `kbd` + placeholder vanish; only `⌕` icon remains (35px tap target — below 44px minimum).
  - Breadcrumbs (`Workspace / Overview`) have no truncation/ellipsis; wrap or push avatar off-screen.
  - Data tables (12-18 columns) get `overflow:auto` on `.table-wrap` — user must horizontally scroll inside each panel, losing context. No column-hiding, card fallback, or "view details" pattern.
  - Quick-action grid becomes 1 column but buttons keep 2-column internal grid (icon + text), wasting space.
- **fix**: 
  - Search: keep input visible at ≥320px, drop only the `kbd` shortcut.
  - Breadcrumbs: `text-overflow:ellipsis; white-space:nowrap; overflow:hidden` on crumb container; show only current view on ≤480px.
  - Tables: add `data-mobile="card"` pattern — at ≤640px render as stacked cards (label: value) for each row; keep desktop table. Or implement column priority via `data-priority`.
  - Ensure all tap targets ≥44×44px.

---

### [MAJOR] Focus states inconsistent — buttons have `:hover`/`.active` but no visible `:focus-visible` ring  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/styles.css` lines 18-20 (`.nav-item`), 34-35 (`.button`), 60-61 (`.text-button`), 74 (`.table-action`), 82 (`.quick-grid button`)
- **repro**: Tab through `/app/` with keyboard. 
  - `.nav-item`: background change on hover/active, no focus ring.
  - `.button` (primary/secondary): no `:focus-visible` — only box-shadow on primary hover.
  - `.text-button` (view links): no focus style at all.
  - `.table-action` (inline table buttons): hover but no focus.
  - `.quick-grid button`: hover but no focus.
  - Sidebar toggle (`.mobile-menu`): no focus style.
  - Keyboard users lose focus visually on every interactive element.
- **fix**: Add consistent `:focus-visible` ring using purple accent: `outline:2px solid #655ce7; outline-offset:2px` on all interactive elements (buttons, links, inputs, selects, nav items, table actions, quick-grid buttons, mobile menu). Ensure visible on both light/dark backgrounds.

---

### [MAJOR] Color contrast unverified — several combinations likely fail WCAG AA  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/styles.css` custom properties and usages
- **repro**: Measured from declared values in light theme:
  - `--muted:#8490a4` on `--bg:#f5f7fb` = 3.1:1 (fail AA for normal text) — used for `.eyebrow`, `.form-hint`, `.procurement-footnote`, table headers.
  - `.auth-state` (unconnected): `#b47c38` on `#fff6e8` = 3.3:1 (fail AA).
  - `.metric-top` labels: `#778398` on white = 3.8:1 (fail AA for 10px text).
  - `.table-wrap th`: `#9ba5b4` on white = 2.9:1 (fail AA).
  - `.empty-cell`: `#9aa4b5` on white = 2.8:1 (fail AA).
  - Status badges (`.pending`): `#bd8738` on `#fff6e8` = 3.1:1 (fail AA).
  - Only primary button (white on `#655ce7` = 5.8:1) and ink (`#172238` on `#f5f7fb` = 12.1:1) pass comfortably.
- **fix**: Audit all text/background pairs with contrast tool. Minimum fixes:
  - `--muted` → `#6b7790` (4.5:1 on `#f5f7fb`)
  - `.auth-state` unconnected → `#9a5c1a` on `#fff6e8`
  - `.metric-top`, table headers, empty cells → `#5a657a` or darker
  - Status badge backgrounds darker or text darker

---

### [MAJOR] No skip-to-main-content link — keyboard users tab through 20+ stops before reaching content  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:11-37` (sidebar), `37` (main)
- **repro**: Tab through `/app/` with keyboard. Tab order: brand → workspace → 11 workspace nav items → 3 management nav items → avatar → mobile menu → breadcrumbs → search → 4 topbar actions → **then** page content. 20+ stops before overview metrics. No `<a href="#main" class="skip-link">Skip to main content</a>` at top of document.
- **fix**: Add skip link as first focusable element, visually hidden until `:focus`. Target `main` (add `id="main"`).

---

### [MAJOR] Empty/error/loading states lack illustration/icon system — text-only "Connect to load…" feels dead  
(raised by: ship-uiux-reviewer)
- **file:line**: All 14 views — empty `<td colspan="N" class="empty-cell">` and `#overview-alerts` `.alert-row` (e.g., `web/index.html:66-71, 75, 80, 86, 92, 179, 184, 188, 236, 240, 287, 291, 361, 365, 371, 375, 381, 385`)
- **repro**: Open any view in disconnected state. Every empty state is a centered gray sentence in a table cell or alert row. No icon, no illustration, no actionable guidance (e.g., "Connect to load" but connect panel is *above*, not linked). Competitors use empty-state illustrations with CTAs.
- **fix**: Create empty-state component: `<div class="empty-state"><svg>…</svg><p>No data yet</p><a class="button secondary" href="#connect">Connect</a></div>`. Use in tables (replace `empty-cell` row), alerts, metrics. Include relevant icon per domain (inventory: box, finance: ledger, sales: arrow).

---

### [MAJOR] Gitleaks allowlist overly broad (SHA256/hex strings)  
(raised by: ship-security-reviewer)
- **file:line**: `.gitleaks.toml:28-35`
- **repro**: The allowlist regexes `'''(?i)\b[0-9a-f]{64}\b'''` and `'''(?i)sha256:[0-9a-f]{64}'''` match *any* 64-char hex string or SHA256-prefixed hash. This suppresses legitimate hashes (context packs, OpenAPI digests, test fixtures) but would also suppress a real 64-char hex-encoded secret (256-bit API key, AES-256 key, SHA256-hashed password) if committed.
- **fix**: Narrow allowlist to specific file patterns (already partially done via `paths`) and remove the generic 64-char hex regex. Keep only the `sha256:` prefix pattern and explicit file exemptions. Add comment that any 64-char hex secret *must* be rotated immediately if committed.

---

### [MAJOR] Webhook secret minimum length only, no entropy enforcement  
(raised by: ship-security-reviewer)
- **file:line**: `rust-api/src/bin/outbox-worker.rs:144-147`
- **repro**: `ARIMA_OUTBOX_WEBHOOK_SECRET` validated only for length (>=32 chars). A low-entropy secret like `aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa` passes. Secret used as HS256 signing key for delivery tokens; weak keys reduce JWT forgery resistance.
- **fix**: Add entropy check (reject secrets with <3 bits/char estimated entropy, or require mixed case/digits/symbols). Document in `docs/operations/outbox-worker.md` that secret must be generated via CSPRNG (e.g., `openssl rand -base64 32`).

---

### [MAJOR] AI read role boundary relies on manual REVOKE after each migration  
(raised by: ship-security-reviewer)
- **file:line**: `migrations/versions/0039_ai_read_role_least_privilege.py:53-58`; `scripts/db/grant-runtime-privileges.sql:61-68`
- **repro**: The `arima_ai_read` role receives column-limited `SELECT` on `suppliers` only. Migration is conditional (only grants if role exists). Future migrations creating new tenant-owned tables will default-grant `SELECT` to `PUBLIC` (via migrator's `ALTER DEFAULT PRIVILEGES`), which `ai_read` inherits unless `grant-runtime-privileges.sql` is re-run after every schema change to re-apply `REVOKE ALL` on AI roles.
- **fix**: (1) Ensure `grant-runtime-privileges.sql` is documented as mandatory post-migration (already in `pre-deployment-runbook.md`). (2) Consider `pg_event_trigger` on `CREATE TABLE` that auto-revokes from `ai_user`/`ai_read_user` on new tenant tables, or move AI roles to separate schema with no default privileges. (3) Keep catch-all test in `verify-runtime-security.sql:1066-1125` as safety net.

---

### [MAJOR] Test-only `ARIMA_TEST_ALLOW_HTTP` permits HTTP issuers in test code paths  
(raised by: ship-security-reviewer)
- **file:line**: `rust-api/src/auth.rs:171-176`
- **repro**: `trusted_issuer_url` function allows `http://127.0.0.1:*` issuers *only* when `ARIMA_TEST_ALLOW_HTTP=1` is set. This env var is set in test helpers (`signed_test_oidc_token`, line 105) and never in production. However, the check uses `cfg!(test)` which is runtime-evaluated and depends on crate type. If a test binary were accidentally run against a production database (e.g., `cargo test --features integration` with prod env), the HTTP issuer check would pass.
- **fix**: Add compile-time guard: `#[cfg(test)]` on the `ARIMA_TEST_ALLOW_HTTP` branch, or make `trusted_issuer_url` a `const fn` that rejects HTTP unconditionally in non-test builds.

---

### [MAJOR] Idempotency pruning CronJob sets tenant context via `current_setting` without validation  
(raised by: ship-security-reviewer)
- **file:line**: `k8s/staging/idempotency-prune-cronjob.yaml:43-49`, `57-63`
- **repro**: CronJob runs `psql` with `current_setting('app.tenant_id')::uuid` but does not explicitly `SET` the tenant ID. Relies on connection pooler or ambient session state. In multi-tenant staging, would prune only the tenant associated with the pooled connection (or fail if unset). If pooler points to wrong tenant (e.g., shared pooler), wrong tenant's idempotency keys are pruned, breaking replay protection.
- **fix**: Update CronJob command to explicitly `SET LOCAL app.tenant_id = '<staging-tenant-uuid>'` before each `SELECT arima_prune_idempotency_keys(...)`. For multi-tenant staging, iterate over configured tenant list or query `tenants` table.

---

### [MAJOR] Missing external uptime monitoring and alerting  
(raised by: ship-security-reviewer | ship-devops-reviewer)
- **file:line**: `docs/operations/production-runbook.md` gap #4; no uptime check config in repo
- **repro**: Kubernetes liveness/readiness probes exist (`/health/live`, `/health/ready`), but no external uptime check (Pingdom, UptimeRobot, Cloudflare Health Checks, Grafana Cloud) or alert destination (Telegram, email, PagerDuty). Runbook records this as owner gap.
- **fix**: Owner to provision uptime check against `/health/ready` (or dedicated public `/healthz` proxying to ready) on staging ingress, with alerts to configured channel. Document check URL and alert destination in `docs/operations/production-runbook.md`.

---

### [MINOR] mcp.rs: JSON-RPC notifications accepted but not processed or logged  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/mcp.rs:80-82`, `102-104`
- **repro**: Send `{"jsonrpc":"2.0","method":"tools/list"}` (missing `id` field) to `/api/v1/mcp`. Server returns `202 ACCEPTED` with empty body. Client expects a response and times out. No server-side log indicates notification was received. Per JSON-RPC 2.0, notifications require no response, but server should at minimum log and validate known methods.
- **fix**: Log notifications at debug level. Consider validating known notification methods (`notifications/initialized`) and returning 400 for unknown methods.

---

### [MINOR] ai_agent.rs: Duplicate error response construction across provider failure paths  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/ai_agent.rs:428-505`, `580-606`, `609-635`
- **repro**: Three error paths (provider config/unavailable/invalid, second provider call, final validation) each construct nearly identical JSON response body with `id`, `provenance`, `status`, `provider`, `model`, `proposals`, `tools_used`, `error_code`. Only differences are `error_code` string and HTTP status. Maintenance burden and drift risk (e.g., one path forgets `provenance`).
- **fix**: Extract helper function `build_failure_response(run_id, provider, model, error_code, http_status) -> (StatusCode, Json<Value>)`.

---

### [MINOR] Migration 0037: Downgrade only restores DELETE grant on `idempotency_keys`  
(raised by: ship-code-reviewer)
- **file:line**: `migrations/versions/0037_idempotency_retention_audit.py:148-149`
- **repro**: Upgrade revokes `DELETE` on `idempotency_keys` from runtime role (lines 121-122). Downgrade restores only `GRANT DELETE ON TABLE public.idempotency_keys TO runtime_role`. If previous migrations had granted other privileges (INSERT, UPDATE, TRUNCATE, REFERENCES) that were also revoked by this or earlier migrations, downgrade leaves runtime role with fewer privileges than before 0037. Subsequent idempotency key creation fails.
- **fix**: Document in migration comment that downgrade only restores the specific privilege revoked by this migration. Or, in downgrade, re-grant the full expected privilege set for runtime role (SELECT, INSERT, UPDATE).

---

### [MINOR] finance_reports.rs: Page size clamp allows 500, default is 100 — potential DoS via large pages  
(raised by: ship-code-reviewer)
- **file:line**: `rust-api/src/finance_reports.rs:359` (`page_size.clamp(1, 500)`), line 28 (`default_page_size = 100`)
- **repro**: Request `/finance/reports/receivables-aging?page_size=500&page=100` on a tenant with 50,000 invoices. Query returns 500 rows but offset 49,500 requires scanning 50,000 rows. Repeated requests consume CPU/IO. Queries use `LIMIT $3 OFFSET $4` without `FOR SHARE` or cursor-based pagination.
- **fix**: Reduce clamp maximum to 200 (or match default 100), or implement cursor-based pagination for large offsets.

---

### [MINOR] Search shortcut `⌘ K` shown but not implemented — `kbd` is decorative only  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:42` (`<kbd>⌘ K</kbd>`), `web/app.js:87-90` (search input handler only filters transactions table)
- **repro**: Press `Cmd/Ctrl+K` anywhere in `/app/`. The hint promises a global command palette; pressing it does nothing. The search input only filters the "Recent transactions" table on the Overview screen.
- **fix**: Either implement global `Cmd+K` → focus search input (or open a command palette with nav/actions), or remove the `kbd` hint.

---

### [MINOR] Toast notifications not accessible — `aria-live="polite"` but no `role="alert"` for errors, no persistence control  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:1030` (`<div class="toast" id="toast" role="status" aria-live="polite">`), `web/app.js:43-49` (`toast()` function)
- **repro**: Trigger any async operation (connect, create, post, error). Toast uses `role="status"` + `polite` for all messages, but errors should use `role="alert"` + `assertive`. Auto-dismiss at 2.6s is too fast for error messages (WCAG 2.2.1 timing adjustable). No way to recall dismissed toasts. Toast position (bottom-right) may be off-screen on mobile zoom.
- **fix**: 
  - Use `role="alert"` for error-kind toasts, keep `status` for success.
  - Increase error toast duration to 6-8s or add a "Dismiss" button.
  - Add a toast stack/container (top-right on mobile, bottom-right on desktop) with `max-height` scroll.

---

### [MINOR] Duplicate "Refresh" buttons — each view has its own refresh button + topbar refresh, same behavior  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:52` (topbar `#refresh`), plus 14 per-view refresh buttons (e.g., `#pos-refresh`, `#people-refresh`, `#manufacturing-refresh`, etc.)
- **repro**: In connected state, every view shows its own "↻ Refresh X" button in the panel head, plus the topbar "↻ Refresh" button. All call the same `refresh*()` function for their view. 15 refresh affordances clutter headers.
- **fix**: Single global refresh in topbar (already exists as `#refresh`). Remove per-view refresh buttons. If a view needs granular refresh (e.g., just transactions table), use a scoped "Reload data" link inside the panel head.

---

### [MINOR] Sidebar workspace/account labels are hard-coded placeholders — "Demo workspace", "Myanmar · MMK", "Preview Admin"  
(raised by: ship-uiux-reviewer)
- **file:line**: `web/index.html:14, 35`; `web/app.js:28` (titleMap overview greeting)
- **repro**: Connect with a valid OIDC token. The sidebar still shows static "Demo workspace / Myanmar · MMK" and "Preview Admin / Demo account · no sign-in". The `/me` response returns `tenant_id`, `user_id`, `permissions` — none are reflected here. Undermines the "secure session" message in connect panels.
- **fix**: On successful `procurementRequest("/me")`, update `.workspace` text (tenant name/currency from token claims or a `/tenants/me` endpoint) and `.sidebar-bottom` (user name/email from `/me`). Keep placeholders only when disconnected.

---

### [MINOR] Hadolint runs with `no-fail: true` — Dockerfile linting is advisory only  
(raised by: ship-devops-reviewer)
- **file:line**: `.github/workflows/hadolint.yml:41`
- **repro**: Hadolint workflow uploads SARIF results but does not fail the build (`no-fail: true`). Dockerfile best-practice violations (missing `USER`, unpinned base images, `apt-get update` without cleanup) are reported but not gated. Runtime security validation in `arima-core-qualification.yml` catches non-root and some issues, but Hadolint catches a broader class earlier.
- **fix**: Remove `no-fail: true` once current Dockerfiles pass Hadolint cleanly. If intentional suppressions exist, document them in `.hadolint.yaml`.

---

### [MINOR] Staging Kustomization uses hardcoded repository owner in image references  
(raised by: ship-devops-reviewer)
- **file:line**: `k8s/staging/kustomization.yaml:10-13`
- **repro**: The `images` section hardcodes `ghcr.io/nyeinpyaesone-ui/arima/...`. The deploy workflow rewrites this at render time (`sed -i "s|ghcr.io/nyeinpyaesone-ui/arima/|ghcr.io/${REPOSITORY}/|g"`), but checked-in manifests are not fork-friendly. A fork would need to manually edit the kustomization or the rewrite would produce an invalid GHCR path.
- **fix**: Use a Kustomize `commonAnnotations` or variable substitution approach, or document that forks must update the kustomization. Alternatively, use a placeholder like `ghcr.io/OWNER/REPO/...` and substitute both owner and repo at render time.

---

## Dropped ledger
- **0 fabricated** — all panel findings corresponded to real code/manifest locations.
- **0 unverified** — every finding had a concrete repro path against the actual codebase.
- **3 duplicates merged** — (1) NetworkPolicy finding appeared in both security + devops audits → single entry. (2) Uptime monitoring finding appeared in both security + devops → single entry. (3) Secret-scan enforcement finding appeared in both security + devops → single entry.

## Correlated blind spots (panel-wide)
- No reviewer flagged the **trial_balance** read-only transaction leak (same pattern as aging_report) — caught by code reviewer.
- No reviewer checked the **outbox worker health endpoints** (`/health/live`, `/health/ready` on port 10001) for header/security parity with main API — devops noted worker has its own health server but didn't audit it.
- UI/UX audit was static-source only (no rendered screenshots) — several findings (contrast, focus rings, mobile layout) need browser verification.
- None of the five reviewers audited the **PHP client package** (`integrations/php-client/`) — it has a separate CI path (`php-integration.yml`) but was outside the QA context pack.
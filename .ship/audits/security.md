# Security audit — arima (AI least-privilege DB role, issue #112)
## Summary: 0 critical · 1 major · 2 minor

Scope: the diff for issue #112 (least-privilege `arima_ai` database role for the `procurement.search_suppliers` AI tool) — `migrations/versions/0036_ai_least_privilege.py`, `rust-api/src/ai_agent.rs`, `rust-api/src/ai_tools.rs`, `rust-api/src/main.rs`, `scripts/db/bootstrap-roles.sql`, `scripts/db/grant-runtime-privileges.sql`, `scripts/db/verify-runtime-security.sql`, `scripts/dev-env-setup.sh`, `.github/workflows/arima-core-qualification.yml`, `docs/operations/environment-variables.md`, `tests/test_tenant_rls.py`.

Reviewed for: authn/authz, injection, SSRF, secret handling, untrusted-data boundary, tenant isolation, financial-data protection, webhook/billing integrity. No webhook/billing changes in this diff.

---

### [MAJOR] CI does not provision the `arima_ai` role nor configure `ARIMA_DB_AI_URL`, so the least-privilege AI code path is dead/unverified in CI and the grant/verify gate errors

- Where: `.github/workflows/arima-core-qualification.yml:201-228` (inline role provisioning creates `arima_runtime`, `arima_outbox_worker`, `arima_migrator` but not `arima_ai`); `:174-175` (`ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` set but no `ARIMA_DB_AI_URL`); `:406-407` (`grant-runtime-privileges.sql` + `verify-runtime-security.sql` run against the main `arima_ci` database where `arima_ai` does not exist). Related: `scripts/db/grant-runtime-privileges.sql:49-53`, `migrations/versions/0036_ai_least_privilege.py:53-65`, `scripts/db/verify-runtime-security.sql:787-831`, `rust-api/src/ai_tools.rs:173-196`, `rust-api/src/main.rs:300-311`.
- Weakness: CI never creates the `arima_ai` role (the transient port-5433 `dev-env-setup.sh` smoke stack at line 270 creates it but is torn down at :280-281 before the :406-407 grant/verify step). `grant-runtime-privileges.sql:49` runs `REVOKE ALL ON ALL TABLES IN SCHEMA public FROM arima_ai` (and the same for sequences/functions) with no `IF EXISTS` guard, which errors `role "arima_ai" does not exist` under `ON_ERROR_STOP=1` — failing the "Apply and verify least-privilege runtime grants" CI step. Migration 0036's grants are a no-op (guarded by `IF EXISTS rolname='arima_ai'`), and `verify-runtime-security.sql:787-831`'s AI-role assertions evaluate to division-by-zero (`EXISTS` is false) when the role is absent. Because `ARIMA_DB_AI_URL` is never set, `AppState.ai_database` is `None` in CI (`main.rs:300-311`), so `execute_read_tool` falls back to the `arima_runtime` pool (`ai_tools.rs:173-196`, `else` branch at :198-211) — the blanket-DML application role — instead of the restricted `arima_ai` role.
- Attack path: A regressor who weakens or removes the AI least-privilege grants is not caught by CI: the role is absent, so the verifier's AI assertions error out and the grant step errors before verifying anything. Separately, in CI the AI supplier-read executes against the privileged `arima_runtime` role rather than the restricted `arima_ai` role, so a buggy or expanded tool query is not contained at the database layer during CI. The change as written breaks CI's own security-verification gate, leaving the core control of this PR untested.
- Fix: Create `arima_ai` (`NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS LOGIN`, password) in CI role provisioning; set `ARIMA_DB_AI_URL` so `state.ai_database` is `Some` and the AI pool path is exercised; run `grant-runtime-privileges.sql` + `verify-runtime-security.sql` against a database where `arima_ai` exists.

### [MINOR] `verify-runtime-security.sql` does not assert `arima_ai` lacks activatable (SET-reachable/MEMBER) privileged role membership

- Where: `scripts/db/verify-runtime-security.sql:570-757` (the `pg_temp.arima_forbidden_acl` membership/escalation scan probes only `arima_runtime` and `arima_outbox_worker`); `:787-831` (`arima_ai` is checked only for direct role attributes and direct table/column/function privileges, never for `MEMBER`/`SET` reachability).
- Weakness: `arima_ai` is created `NOINHERIT` with no membership (`scripts/db/bootstrap-roles.sql:46-56`), but the verifier never asserts `arima_ai` has no activatable membership in a privileged role. An operator who later runs `GRANT arima_runtime TO arima_ai` (with `SET`) lets `arima_ai` execute `SET ROLE arima_runtime` and obtain blanket DML on `journal_entries`, `stock_movements`, `audit_events`, `integration_outbox`, etc.; the verifier would not flag it because the scan only covers the runtime and worker roles.
- Attack path: Operator misconfiguration grants `arima_ai` membership in a privileged role. `arima_ai` has `LOGIN` (`bootstrap-roles.sql:47`), so an attacker with `ARIMA_DB_AI_URL` connects directly as `arima_ai`, runs `SET ROLE arima_runtime`, then issues DML against financial/inventory/audit/outbox tables. The runtime ACL verifier (supposed to catch this) only scans `arima_runtime` and `arima_outbox_worker`, so the escalation goes undetected.
- Fix: Extend `pg_temp.arima_forbidden_acl`/the membership scan to also probe `arima_ai`, or add an explicit assertion that `pg_has_role(ai_oid, privileged_role, 'MEMBER')` and `('SET')` are false for all privileged roles.

### [MINOR] Migration/grants revoke direct function privileges from `arima_ai` but leave `EXECUTE` granted to `PUBLIC` on public-schema functions intact

- Where: `migrations/versions/0036_ai_least_privilege.py:53-65` (upgrade: `REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM arima_ai`, then grants only supplier `SELECT`); `scripts/db/grant-runtime-privileges.sql:49-53` (same unconditional `REVOKE ALL ... FROM arima_ai` on functions).
- Weakness: `REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM arima_ai` removes privileges granted directly to `arima_ai`, but it does NOT revoke the default `EXECUTE` granted to `PUBLIC` on functions. `arima_ai` (which has `LOGIN`, `bootstrap-roles.sql:47`) can still invoke any PUBLIC-executable function, including `SECURITY DEFINER` functions that run with the function owner's privileges — bypassing the table-level revokes.
- Attack path: If any `SECURITY DEFINER` function exists in `public` with `EXECUTE` granted to `PUBLIC` (the default), an attacker connecting as `arima_ai` via `ARIMA_DB_AI_URL` calls it and executes with the function owner's privileges, potentially reading or writing `journal_entries`, `stock_movements`, `audit_events`, `integration_outbox` despite the table-level revokes. The verifier's AI function checks (:825-830) cover only a handful of named routines, not PUBLIC-granted `EXECUTE` generally.
- Fix: Revoke `EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC` (or explicitly remove PUBLIC's default and re-grant only needed functions to `arima_ai`), audit `SECURITY DEFINER` routines, and keep `verify-runtime-security.sql` AI checks covering `has_function_privilege(:'ai_user', ..., 'EXECUTE')` for all sensitive routines.

---

## Controls verified — no finding

- **Injection**: every `ai_tools.rs` query is parameterized (`$1`/`$2`; the `ILIKE` pattern is a bound parameter, not interpolated). The migration quotes the role identifier via `identifier_preparer.quote` (`0036_ai_least_privilege.py:17-21,29`), so `ARIMA_DB_AI_USER` cannot inject through the dynamic `EXECUTE` in the `DO` block.
- **Authn/authz**: AI agent endpoints require `ai.agent.use` / `ai.agent.read` plus an idempotency key (`ai_agent.rs:337,341-349,697-700`). `execute_read_tool` re-authorizes in-transaction and enforces `principal.tenant_id == tenant && principal.user_id == actor` (`ai_tools.rs:142-145`), so a caller cannot read another tenant's suppliers or impersonate another user. The only registered tool is `procurement.search_suppliers` (`ai_tools.rs:61-63,107-115`).
- **Tenant isolation**: `execute_read_tool` sets `app.tenant_id` transaction-locally on both pools (`domain::set_tenant` = `set_config('app.tenant_id', $1, true)`, `domain.rs:76-85`); `arima_ai` is `NOBYPASSRLS` so forced RLS on `suppliers` applies (`tests/test_tenant_rls.py:1173-1194`).
- **Financial-data protection**: `arima_ai` has no privileges on `journal_entries`, `stock_movements`, `stock_balances`, `audit_events`, `integration_outbox`, `ai_agent_runs` (`verify-runtime-security.sql:801-824`); it cannot write and is restricted to four `suppliers` columns.
- **Secrets**: no secret values printed, committed, or placed in URLs/query strings/client bundles. `.devcontainer/.env` is gitignored and written mode `0600` (`dev-env-setup.sh:38-80,66-67`); CI uses run_id-scoped ephemeral passwords (`arima-core-qualification.yml:174-175`). Treat `ARIMA_DB_AI_URL`/`ARIMA_DB_AI_PASSWORD` like the other DB credentials.

## Recommendations (informational / hardening)

- Set `ARIMA_DB_AI_URL` in CI (requires the `arima_ai` role + password) so the AI pool path (`ai_tools.rs:173-196`) is exercised under `arima_ai`, not only the `arima_runtime` fallback.
- When the not-yet-wired MCP endpoint (`can_use_tool`/`tool_descriptors`/`ToolAuditContext::mcp_tool_call`, `ai_tools.rs:48-105`) is wired, route execution through `execute_read_tool` (validate + permission check + tenant-scoped `set_config` + least-privilege `ai_pool` connection) rather than a separate path.
- Keep `ARIMA_DB_AI_URL`/`ARIMA_DB_AI_PASSWORD` out of logs, build arguments, and frontend bundles; rotate if ever committed or logged.

## Evidence method

Read-only review of the changed files listed above plus the CI workflow role-provisioning and grant/verify steps; no live system was exploited or modified. Secret values are referenced by location only and are not reproduced in this report.

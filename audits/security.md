# Security audit — arima (AI DB least-privilege, issue #112)
## Summary: 0 critical · 2 major · 4 minor

Scope: `scripts/db/grant-runtime-privileges.sql`, `scripts/db/verify-runtime-security.sql`,
`migrations/versions/0036_ai_least_privilege.py`, `tests/test_tenant_rls.py`,
`rust-api/src/ai_tools.rs`, `rust-api/src/ai_agent.rs`,
`docs/operations/environment-variables.md`.

Reviewed for: least privilege, fail-closed authorization, runtime DELETE on ai_agent_runs,
AI role writes to financial/inventory tables, forced RLS on suppliers, injection, SSRF,
secret handling, untrusted-data boundary.

---

### [MAJOR] verify-runtime-security.sql never asserts arima_ai lacks activatable (MEMBER/SET) privileged-role membership

- Where: `scripts/db/verify-runtime-security.sql:570-757` (the `pg_temp.arima_forbidden_acl`
  membership/escalation scan probes only `arima_runtime` and `arima_outbox_worker`); `:787-831`
  (the `arima_ai` assertion block checks direct role attributes and direct table/column/function
  privileges only, never `MEMBER` or `SET` reachability).
- Weakness: `arima_ai` is created `NOINHERIT` with no membership, but the verifier never asserts
  that `arima_ai` cannot activate membership in a privileged role via `SET ROLE`. The direct
  privilege matrix (lines 787-831) would pass even if `arima_ai` were later granted membership
  in `arima_runtime` with `SET TRUE`, because the scan only probes the runtime and worker roles.
- Attack path: An operator (or compromised migration/runner) runs
  `GRANT arima_runtime TO arima_ai WITH INHERIT FALSE, SET TRUE`. An attacker who obtains
  `ARIMA_DB_AI_URL` connects directly as `arima_ai` (the role has `rolcanlogin = true`,
  asserted at line 793), runs `SET ROLE arima_runtime`, and immediately gains blanket DML on
  `journal_entries`, `stock_movements`, `audit_events`, `integration_outbox`, `stock_balances`,
  etc. — the exact tables the least-privilege design is meant to shield from the AI role. The
  verifier (supposed to catch this drift) only scans `arima_runtime` and `arima_outbox_worker`,
  so the escalation passes undetected.
- Fix: Extend the `pg_temp.arima_forbidden_acl`/membership scan to also probe `arima_ai`, or add
  explicit assertions that `pg_has_role(ai_oid, privileged_role, 'MEMBER')` and
  `pg_has_role(ai_oid, privileged_role, 'SET')` are false for all privileged roles.

---

### [MAJOR] REVOKE ALL on functions from arima_ai does not remove PUBLIC-granted EXECUTE; SECURITY DEFINER functions bypass table-level revokes

- Where: `scripts/db/grant-runtime-privileges.sql:49-53`
  (`REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM :"ai_user` removes only direct grants);
  `migrations/versions/0036_ai_least_privilege.py:53-65` (same unconditional revoke from `arima_ai`);
  `scripts/db/verify-runtime-security.sql:825-830` (AI function checks cover only six named
  routines, not PUBLIC-granted EXECUTE generally).
- Weakness: PostgreSQL grants `EXECUTE` to `PUBLIC` on functions by default. `REVOKE ALL ... FROM
  arima_ai` revokes privileges granted directly to `arima_ai`, but it does NOT revoke the default
  `PUBLIC` EXECUTE. `arima_ai` (which has `LOGIN`, per `bootstrap-roles.sql` and is asserted
  `rolcanlogin = true` at verify line 793) can therefore invoke any PUBLIC-executable function,
  including `SECURITY DEFINER` routines that execute with the function owner's privileges —
  bypassing the table-level revokes that restrict `arima_ai` to supplier `SELECT`.
- Attack path: If any `SECURITY DEFINER` function exists in `public` with `EXECUTE` granted to
  `PUBLIC` (the default), an attacker connecting as `arima_ai` via `ARIMA_DB_AI_URL` calls it and
  executes with the function owner's privileges, reading or writing `journal_entries`,
  `stock_movements`, `audit_events`, `integration_outbox` despite the table-level revokes.
- Fix: Revoke `EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC` (or audit `SECURITY DEFINER`
  routines and restrict `PUBLIC` EXECUTE, re-granting only needed functions to `arima_ai`), and
  extend `verify-runtime-security.sql` AI checks to assert no function `EXECUTE` is reachable by
  `arima_ai` through `PUBLIC`.

---

### [MINOR] Migration 0036 downgrade does not restore pre-migration privileges

- Where: `migrations/versions/0036_ai_least_privilege.py:69-84`.
- Weakness: `downgrade()` revokes all schema/table/sequence/function/routine privileges from the
  AI role but does not re-grant the pre-0036 state (`USAGE ON SCHEMA public` plus
  `SELECT (id, code, name, is_active) ON TABLE public.suppliers`, as established by
  `bootstrap-roles.sql` and `grant-runtime-privileges.sql:53`). After downgrade the role has zero
  privileges rather than the pre-0036 state.
- Attack path / failure scenario: A rollback of migration 0036 leaves `arima_ai` with no access at
  least, breaking the `procurement.search_suppliers` AI tool path (it would fail with
  `SERVICE_UNAVAILABLE` on every supplier search). The migration is not fully reversible.
- Fix: In `downgrade()`, conditionally re-grant `USAGE ON SCHEMA public` and
  `SELECT (id, code, name, is_active) ON TABLE public.suppliers` to the AI role, matching the
  pre-0036 state. Or document the migration as one-way/irreversible.

---

### [MINOR] SQL injection via ARIMA_DB_AI_USER interpolation in migration 0036 DO block

- Where: `migrations/versions/0036_ai_least_privilege.py:17-21,35` — `_ai_identifier()` reads
  `os.environ.get("ARIMA_DB_AI_USER", "arima_ai").strip()` into `ai_role_raw`, and line 35
  interpolates it directly into a SQL string literal: `WHERE rolname = '{ai_role_raw}'`.
- Weakness: The env var is embedded unescaped into a PL/pgSQL `IF EXISTS` string literal. If
  `ARIMA_DB_AI_USER` contains a single quote (e.g. `arima_ai'; DROP TABLE suppliers; --`), the
  injected SQL executes with the migration runner's privileges inside the `DO $$ ... $$` block.
- Attack path: An operator (or anyone who can set the env var before `alembic upgrade`) sets
  `ARIMA_DB_AI_USER` to a payload that breaks out of the string literal. The injected statement
  runs as the migrator role during migration, potentially dropping tables, altering privileges, or
  exfiltrating data.
- Fix: Use a parameterized query (`EXECUTE ... USING ai_role_raw`) or properly escape single quotes
  in `ai_role_raw` before interpolating into the SQL string literal.

---

### [MINOR] verify-runtime-security.sql AI role section has incomplete table coverage

- Where: `scripts/db/verify-runtime-security.sql:787-831`.
- Weakness: The AI-role assertion block explicitly checks no privileges on only six tables
  (`journal_entries`, `stock_movements`, `stock_balances`, `audit_events`, `integration_outbox`,
  `ai_agent_runs`). It does not assert schema `USAGE` is held (nor that it is the only schema
  privilege), and it does not cover other financial/inventory tables that the test suite protects
  (`purchase_orders`, `goods_receipts`, `sales_invoices`, `supplier_invoices`, `budgets` at
  `tests/test_tenant_rls.py:1143-1155`). The `REVOKE ALL ON ALL TABLES` in the grant script
  implicitly covers everything, but the verifier's explicit coverage is incomplete — a future table
  added without a corresponding `REVOKE ALL` would not be flagged.
- Attack path / failure scenario: If a future migration creates a new sensitive table and the grant
  script's blanket `REVOKE ALL ON ALL TABLES` is accidentally omitted or narrowed, the verifier
  would not catch the AI role gaining implicit access unless that table is added to the explicit
  list.
- Fix: Add an explicit schema-`USAGE` check and either extend the table list to cover all
  financial/inventory/audit/outbox tables, or add a catch-all assertion that `arima_ai` has no
  table-level privileges on any table except `public.suppliers` (column-level SELECT on four named
  columns only).

---

### [MINOR] execute_read_tool writes the audit event on the main pool, not the AI pool

- Where: `rust-api/src/ai_tools.rs:173-237`.
- Weakness: When `ai_pool` is `Some`, the suppliers `SELECT` runs on `ai_tx` (the AI pool, committed
  at lines 193-196), but the audit record is written on `tx` (the main application pool, lines
  224-237). If `domain::audit(&mut tx, ...)` fails, `tx` is not committed and the function returns
  `StatusCode::SERVICE_UNAVAILABLE`. The read already happened and was committed on `ai_tx`, but the
  audit event is lost and the caller records the run as `tool_execution_failed`.
- Attack path / failure scenario: AI database is healthy; main database has a transient issue during
  audit write. The supplier search succeeds but is recorded as failed; no audit trace of the tool
  execution exists, weakening the non-repudiation/audit requirement for AI tool usage.
- Fix: Treat audit failure as non-fatal for the tool result (log and continue), or commit `tx`
  separately for the audit. At minimum, document that audit is best-effort on the `ai_pool` path.

---

## Controls verified — no finding

- **Least privilege on suppliers**: `grant-runtime-privileges.sql:49-53` revokes all table/sequence/
  function privileges from `ai_user`, then grants only `SELECT (id, code, name, is_active)` on
  `public.suppliers`. Migration `0036.py:63` mirrors this.
- **No runtime DELETE on ai_agent_runs**: `grant-runtime-privileges.sql:29` revokes DELETE on
  `ai_agent_runs` from `runtime_user`; `verify-runtime-security.sql:83` asserts it. The AI role has
  no privileges on `ai_agent_runs` at all (verify lines 821-824).
- **AI role may not write to financial/inventory tables**: verify lines 801-824 assert no
  SELECT/INSERT/UPDATE/DELETE on `journal_entries`, `stock_movements`, `stock_balances`,
  `audit_events`, `integration_outbox`, `ai_agent_runs` for `ai_user`.
- **Forced RLS on suppliers**: `suppliers` has a `tenant_id` column (confirmed at
  `tests/test_tenant_rls.py:1238-1239`); the verify script's table scan (lines 15-40) requires RLS
  enabled AND forced on every `tenant_id` table. `arima_ai` is `NOBYPASSRLS` (verify line 792), so
  forced RLS applies to its supplier reads.
- **Fail-closed authorization in Rust**: `execute_read_tool` re-authorizes in-transaction and
  enforces `principal.tenant_id == tenant && principal.user_id == actor`
  (`ai_tools.rs:142-145`). The only registered tool is `procurement.search_suppliers`
  (`ai_tools.rs:61-63,107-115`). `can_use_tool` denies all unregistered tools (`ai_tools.rs:71-72`).
- **Injection**: All `ai_tools.rs` queries are parameterized (`$1`/`$2`; the `ILIKE` pattern is a
  bound parameter). `ai_agent.rs` queries use `.bind()` throughout. The migration quotes the role
  identifier via `identifier_preparer.quote` (`0036.py:17-21,29`), so `ARIMA_DB_AI_USER` cannot
  inject through the GRANT/REVOKE `EXECUTE` statements — only through the `IF EXISTS` literal
  (reported above as minor).
- **Transaction boundaries**: No transaction is held across a network call. `create_run` commits its
  setup transaction before `provider.complete()`; `finalize_run` opens a new transaction afterward
  (`ai_agent.rs:436-438`). `execute_read_tool` uses short-lived transactions on separate pools.
- **Secrets**: No secret values are printed, committed, or placed in URLs/query strings/client
  bundles. `ARIMA_DB_AI_URL` is documented at `docs/operations/environment-variables.md:34` as an
  optional PostgreSQL URL using the `arima_ai` role; it must be treated like other DB credentials.
- **Dead-code scaffolding**: `can_use_tool`/`tool_descriptors`/`ToolAuditContext::mcp_tool_call`
  (`ai_tools.rs:65-105`) are `#[allow(dead_code)]` scaffolding permitted by AGENTS.md, with unit
  tests covering them. No MCP endpoint is wired yet.

## Evidence method

Read-only review of the seven files in scope plus the existing `.ship/audits/security.md` and
`audits/devops.md` for context. No live system was exploited or modified. Findings marked as
incorrect in prior audits (test transaction-abort masking, cross-tenant isolation test gap,
hardcoded `'arima_ai'` role name) were re-checked against the actual code and are not reported,
because the tests use separate transactions per operation, the tenant-isolation test does seed two
tenants, and migration 0036 reads the role name from `ARIMA_DB_AI_USER` rather than hardcoding it.
Secret values are referenced by location only and are not reproduced in this report.
# Code audit — ARIMA (phase 4 expert QA)
## Summary: 0 critical · 4 major · 5 minor  (tests: not run — no local Docker/PostgreSQL available)

---

### [MAJOR] Migration 0036 `_conditional_sql` hardcodes `'arima_ai'` role name instead of using the `ai_role` parameter

- Where: `migrations/versions/0036_ai_least_privilege.py:29,36`
- Bug: `_conditional_sql(ai_role, statements)` receives `ai_role` (a quoted identifier from `_ai_identifier()`) but never uses it inside the function. The `IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'arima_ai')` check on line 36 and the unused `quoted_role` on line 29 are both hardcoded to `'arima_ai'` / `"arima_ai"`.
- Failure scenario: Deploy with `ARIMA_DB_AI_USER=arima_ai_prod` (or any non-default name). `_ai_identifier()` quotes `arima_ai_prod`, so the GRANT/REVOKE statements target the right role. But `IF EXISTS` looks for `arima_ai`, which doesn't exist, so the entire DO block body is skipped. The role ends up with zero privileges. At runtime, `execute_read_tool` with `ai_pool` attempts `SELECT ... FROM suppliers` as `arima_ai_prod`, gets a permission error, and returns `SERVICE_UNAVAILABLE`. The migration appears to succeed but silently grants nothing.
- Fix: Pass the unquoted role name into `_conditional_sql` and use it in the `IF EXISTS` check (e.g. `rolname = $1`-style or a properly quoted string literal). Remove the unused `quoted_role` line or make it use the `ai_role` parameter.

---

### [MAJOR] `test_ai_role_cannot_access_financial_tables` runs all operations in one transaction; aborted transaction masks permission failures

- Where: `tests/test_tenant_rls.py:1129-1170`
- Bug: The test acquires one connection/transaction via `sync_engine.begin()` and then loops over 11 tables × 4 operations. The first `SELECT` that fails with `DBAPIError` (missing privilege) aborts the PostgreSQL transaction. Every subsequent `INSERT`/`UPDATE`/`DELETE` then fails with "current transaction is aborted, commands ignored until end of transaction block" — still a `DBAPIError`, so `pytest.raises(DBAPIError)` catches it, but not because the privilege check rejected it.
- Failure scenario: The test passes even if `arima_ai` somehow had INSERT/UPDATE/DELETE on `journal_entries`, because by the time those operations run the transaction is already aborted. It does not verify that writes are rejected by missing table-level privileges.
- Fix: Run each operation in its own transaction (separate `sync_engine.begin()` blocks, as `test_audit_events_reject_update_and_truncate` already does at lines 985-1009), or issue `ROLLBACK` after each expected failure before the next operation.

---

### [MAJOR] `test_ai_role_is_read_only_suppliers_only` — UPDATE and DELETE "pass" only because the prior INSERT aborted the transaction

- Where: `tests/test_tenant_rls.py:1090-1122`
- Bug: Same single-transaction problem. `SELECT suppliers` succeeds (transaction stays open). `INSERT suppliers` fails (missing INSERT privilege), aborting the transaction. `UPDATE` and `DELETE` then fail due to the aborted transaction, not due to missing UPDATE/DELETE privileges.
- Failure scenario: The test would pass even if `arima_ai` had UPDATE/DELETE on `suppliers`, because those statements never actually execute against the table — they fail at the transaction-aborted stage.
- Fix: Wrap each of INSERT, UPDATE, DELETE in its own transaction (or roll back after each failure) so each is independently verified as rejected by privileges.

---

### [MAJOR] `test_ai_role_enforces_tenant_isolation_via_rls` does not test cross-tenant isolation

- Where: `tests/test_tenant_rls.py:1173-1194`
- Bug: The test sets `app.tenant_id` to the all-zeros UUID and then the all-ones UUID — neither is a real tenant. It asserts `count(*) == 0` in both cases. This would be true even without RLS: a non-existent tenant simply matches no rows. It does not insert supplier rows for two real tenants and verify tenant A sees only tenant A's rows while tenant B is blocked.
- Failure scenario: If forced RLS were dropped from `suppliers` but column-level SELECT were retained, `SELECT count(*) FROM suppliers` with any tenant context would return all suppliers across all tenants. This test would still pass (it never inserts rows or checks for cross-tenant leakage).
- Fix: Seed suppliers for two distinct tenants, set `app.tenant_id` to tenant A, assert tenant A's rows are visible and tenant B's rows are not (count == tenant A's row count). Then repeat for tenant B.

---

### [MINOR] Migration 0036 downgrade does not restore pre-migration privileges

- Where: `migrations/versions/0036_ai_least_privilege.py:69-84`
- Bug: `downgrade()` revokes all privileges from the AI role but does not re-grant the privileges that existed before migration 0036 (from `bootstrap-roles.sql` line 61 and `grant-runtime-privileges.sql` line 53: `USAGE ON SCHEMA public` + `SELECT (id, code, name, is_active) ON TABLE public.suppliers`). After downgrade, the role has zero privileges rather than the pre-0036 state.
- Failure scenario: A downgrade leaves `arima_ai` with no access at all, breaking any code path that relied on the pre-migration grants. The migration is not fully reversible.
- Fix: In `downgrade()`, re-grant `USAGE ON SCHEMA public` and `SELECT (id, code, name, is_active) ON TABLE public.suppliers` to the AI role (conditional on role existence), matching the pre-0036 state. Or document the migration as one-way/irreversible.

---

### [MINOR] `execute_read_tool` — missing audit event when `ai_pool` path fails at the audit step

- Where: `rust-api/src/ai_tools.rs:173-237`
- Bug: When `ai_pool` is `Some`, the suppliers SELECT runs on `ai_tx` (which is committed), but the audit record is written on `tx` (the main pool). If `domain::audit(&mut tx, ...)` at line 224 fails, `tx` is not committed and the function returns `Err(StatusCode::SERVICE_UNAVAILABLE)`. The read already happened and was committed on `ai_tx`, but the audit event is lost and the caller marks the run as `tool_execution_failed`.
- Failure scenario: AI database is healthy, main database has a transient issue during audit write. The supplier search succeeds but is recorded as failed; no audit trace of the tool execution exists.
- Fix: Treat audit failure as non-fatal for the tool result (log and continue), or commit `tx` separately for the audit. At minimum, document that audit is best-effort on this path.

---

### [MINOR] `verify-runtime-security.sql` AI role section does not explicitly assert schema USAGE or cover all tables

- Where: `scripts/db/verify-runtime-security.sql:787-831`
- Bug: The AI role assertion block checks column-level SELECT on `suppliers`, no column-level writes on `suppliers`, and no table/function privileges on six named tables (`journal_entries`, `stock_movements`, `stock_balances`, `audit_events`, `integration_outbox`, `ai_agent_runs`). It does not assert `USAGE ON SCHEMA public` is held, nor does it explicitly check other tables (e.g. `purchase_orders`, `goods_receipts`, `sales_invoices`, `supplier_invoices`, `budgets`).
- Failure scenario: If a future migration creates a new table and `REVOKE ALL ON ALL TABLES` is accidentally omitted from `grant-runtime-privileges.sql`, the verifier would not catch the AI role gaining implicit access unless that table is added to the explicit list. The `REVOKE ALL` in the grant script implicitly covers everything, but the verifier's explicit coverage is incomplete.
- Fix: Add an explicit `has_any_column_privilege(:'ai_user','public.suppliers','USAGE')`-equivalent schema USAGE check, and consider extending the table list or adding a catch-all assertion that the AI role has no table-level privileges on any table except `suppliers`.

---

### [MINOR] `bootstrap-roles.sql` can create `arima_ai` with an empty password

- Where: `scripts/db/bootstrap-roles.sql:46-56`
- Bug: If `ARIMA_DB_AI_PASSWORD` is unset or empty, `CREATE ROLE ... PASSWORD %L` with an empty value sets `PASSWORD ''`, and `ALTER ROLE` confirms it. `dev-env-setup.sh` defaults `ARIMA_DB_AI_PASSWORD` to empty at line 115.
- Failure scenario: An operator who does not set `ARIMA_DB_AI_PASSWORD` ends up with a login role (`rolcanlogin = true`) that has an empty password. If `pg_hba.conf` permits password-based authentication, this is a credential-free login vector. (Mitigating factor: `ARIMA_DB_AI_URL` is not constructed when the password is empty, so no application path connects as this role; `NOINHERIT NOBYPASSRLS` limits escalation.)
- Fix: Skip role creation / `ALTER ROLE PASSWORD` when `ARIMA_DB_AI_PASSWORD` is empty, or require it to be non-empty (matching the 32-character validation applied to other credentials at line 142).

---

### [MINOR] `/health/ready` does not check the `ai_database` pool

- Where: `rust-api/src/main.rs:148-164`
- Bug: `readiness()` only runs `SELECT 1` against `state.database`. The `ai_database` pool (from `ARIMA_DB_AI_URL`) is never probed.
- Failure scenario: `ARIMA_DB_AI_URL` is configured but the AI database is down. `/health/ready` returns `200 ready`, yet `execute_read_tool` will fail with `SERVICE_UNAVAILABLE` on every supplier search. Minor because the pool is optional and the tool degrades gracefully (falls back to the main pool when `ai_pool` is `None`).
- Fix: Optionally probe `state.ai_database` in `readiness()` when it is `Some`, and report `not_ready` if it fails. (Not required — the pool is optional; listed for completeness.)

---

## Confirmed findings summary

| Severity | Count | File |
|----------|-------|------|
| Critical | 0 | — |
| Major | 4 | `migrations/versions/0036_ai_least_privilege.py` (1); `tests/test_tenant_rls.py` (3) |
| Minor | 5 | `migrations/versions/0036_ai_least_privilege.py`, `rust-api/src/ai_tools.rs`, `scripts/db/verify-runtime-security.sql`, `scripts/db/bootstrap-roles.sql`, `rust-api/src/main.rs` |

## Items reviewed that are NOT findings

- **Type safety / unwrap/panic**: No `.unwrap()` or `.expect()` on untrusted input or production request paths in `ai_tools.rs`, `ai_agent.rs`, or `main.rs`. The only `.expect()` calls are in test code (`ai_agent.rs:861,866,874`) on values that cannot fail in context (serialized JSON, test env vars). `StatusCode::from_u16(...).unwrap_or(...)` at `ai_agent.rs:837` uses a safe fallback.
- **SQL safety**: All queries in `execute_read_tool` (`ai_tools.rs:181-211`) and `ai_agent.rs` use parameterized `.bind()` values. No dynamic SQL, no `AssertSqlSafe` misuse (none needed — no identifier interpolation in Rust SQL).
- **Transaction boundaries**: No database transaction is held across a network call. `create_run` commits its setup transaction before `provider.complete()` (AI provider call), and `finalize_run` opens a new transaction afterward (`ai_agent.rs:436-438`). `execute_read_tool` uses short-lived transactions; the `ai_tx` and `tx` transactions are on separate pools and do not nest.
- **Error handling**: All SQL errors are mapped to `StatusCode::SERVICE_UNAVAILABLE` or `StatusCode::FORBIDDEN` — no SQL internals exposed. Stable codes only.
- **`execute_read_tool` both-paths correctness**: The `ai_pool` and `None` paths are both correct. The `None` path runs auth + SELECT + audit on `tx`. The `Some` path runs auth on `tx`, SELECT on `ai_tx`, audit on `tx`. Tenant context is set via `set_config('app.tenant_id', ..., true)` (transaction-local `SET LOCAL`) on both (`domain.rs:80`).
- **Migration upgrade logic**: The upgrade's revoke-then-grant sequence (`0036.py:53-66`) is correct defense-in-depth. Conditional execution on role existence is safe for environments where bootstrap hasn't run.
- **`verify-runtime-security.sql` AI role attributes**: Lines 787-831 correctly assert `rolsuper=false`, `rolbypassrls=false`, `rolcanlogin=true`, no create/role/inherit attributes, plus the full negative privilege matrix.
- **`can_use_tool` / `tool_descriptors` dead code**: The `#[allow(dead_code)]` items in `ai_tools.rs` are explicitly permitted scaffolding per AGENTS.md, with unit tests covering them.

## Recommended verification

Run `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets --all-features` against a PostgreSQL instance (via GitHub Actions, per AGENTS.md), and run `tests/test_tenant_rls.py` with `ARIMA_DB_ADMIN_URL` set to confirm the verifier passes with migration 0036 applied. Additionally, test migration 0036 upgrade/downgrade with `ARIMA_DB_AI_USER` set to a non-default value to confirm the conditional grant bug and its fix.
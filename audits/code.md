# Code audit — ARIMA ERP Platform
## Summary: 3 critical · 2 major · 4 minor  (tests: pass)

---

### [CRITICAL] finance_reports.rs: Read-only transactions never committed — connection pool exhaustion
- **Where**: `rust-api/src/finance_reports.rs:325-553` (`aging_report`) and `rust-api/src/finance_reports.rs:572-677` (`trial_balance`)
- **Bug**: Both functions call `begin_report()` which starts a transaction, sets REPEATABLE READ isolation, tenant context, and authorization. They then execute SELECT queries but **never commit or roll back the transaction**. The `tx` variable is dropped at function end, triggering an implicit rollback. While functionally correct for read-only queries, this holds a pool connection until the transaction object is dropped, and under load will exhaust the 10-connection pool.
- **Failure scenario**: Sustained load on `/finance/reports/receivables-aging` or `/accounting/reports/trial-balance` with 10+ concurrent requests. All 10 pool connections enter idle-in-transaction state. Subsequent requests (including health checks) hang on `pool.acquire()` until the 5s acquire timeout, then return 503.
- **Fix**: Add `tx.commit().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;` before returning the response, or use `tx.commit()` in a `finally` block. Since these are read-only, `SET TRANSACTION READ ONLY` could also be added after isolation level.

---

### [CRITICAL] ai_tools.rs: SET ROLE not reset on query error — privilege escalation / permission errors
- **Where**: `rust-api/src/ai_tools.rs:174-194`
- **Bug**: When `use_ai_role` is true, the code executes `SET ROLE arima_ai_read`, runs the supplier query, then executes `RESET ROLE`. If the supplier query fails (line 178-189), the `?` operator returns early and `RESET ROLE` is never executed. The connection is returned to the pool still running as `arima_ai_read`. Subsequent borrowers of that connection inherit the AI read role's restricted permissions (column-limited SELECT on suppliers only), causing unexpected permission errors on unrelated queries.
- **Failure scenario**: 
  1. MCP tool call with `use_ai_role=true` executes `procurement.search_suppliers`
  2. Supplier query fails (e.g., network blip, constraint violation)
  3. Connection returned to pool with `SET ROLE arima_ai_read` active
  4. Next request borrows same connection, tries to POST a journal entry → fails with "permission denied" because connection runs as `arima_ai_read` not `arima_runtime`
- **Fix**: Wrap the query in a `try/finally` pattern or use a guard struct that executes `RESET ROLE` on `Drop`. Example:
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
- **Where**: `migrations/versions/0038_outbox_dead_letter_replay.py:236-242` (`BATCH_REPLAY_FUNCTION_SQL`)
- **Bug**: The `outbox_replay_audit` table defines `event_id uuid NOT NULL` (line 22). The batch replay function's audit insert passes `NULL` for `event_id` (line 240: `p_tenant_id, NULL, v_dry_run...`). This will raise `NOT NULL constraint violation` on every batch replay invocation.
- **Failure scenario**: Operator runs `SELECT public.arima_outbox_dead_letter_batch_replay('tenant-uuid', 10, 'replay-token', 'reason')`. Function executes the UPDATE successfully, then fails on audit insert with `ERROR: null value in column "event_id" of relation "outbox_replay_audit" violates not-null constraint`. No audit record is written, operator sees error, replay succeeds but is unaudited.
- **Fix**: The batch replay operates on multiple events, so `event_id` cannot be a single value. Options:
  1. Make `event_id` nullable in the audit table (`ALTER TABLE ... ALTER COLUMN event_id DROP NOT NULL`)
  2. Use a sentinel UUID (e.g., `'00000000-0000-0000-0000-000000000000'`) for batch operations
  3. Insert one audit row per event (defeats batch efficiency)
  Option 1 is simplest and matches the single replay function which always has a specific `event_id`.

---

### [MAJOR] finance_reports.rs: Inconsistent error handling for invalid `as_of` date parameter
- **Where**: `rust-api/src/finance_reports.rs:433-437` (detail query) vs `rust-api/src/finance_reports.rs:497-509` (summary query)
- **Bug**: The detail query catches `sqlx::Error::Database` with code `22007` (invalid datetime format) and returns `400 BAD_REQUEST` with message "as_of must be a valid YYYY-MM-DD date". The summary query catches **all** errors and returns `503 SERVICE_UNAVAILABLE` with "aging summary query failed". If the detail query succeeds (valid date) but the summary query fails for the same date parsing reason (e.g., a different code path hits the same cast), the client receives 503 instead of 400.
- **Failure scenario**: Request with `as_of=2026-13-45` (invalid month/day). Detail query parses the date in the CTE's `COALESCE($2::date, CURRENT_DATE)` — this cast happens during query execution. Both queries use the same parameter binding. However, if a future change modifies the summary query's date handling (e.g., adds another `::date` cast), the error code path diverges.
- **Fix**: Extract date validation to a shared helper before query execution, or apply the same `22007` error handling to the summary query.

---

### [MAJOR] finance_reports.rs: Dynamic SQL construction via `format!` + `AssertSqlSafe` is fragile
- **Where**: `rust-api/src/finance_reports.rs:363-422` (detail query) and `rust-api/src/finance_reports.rs:448-495` (summary query)
- **Bug**: The `aging_report` function builds two large SQL strings using `format!` with interpolated table/column names (`invoice_table`, `allocation_table`, `settlement_table`, `allocation_doc_column`, `party_column`, `settlement_date_column`, `advance_allocations`). These are currently derived from a `match receivables` on a boolean, so values are hardcoded. However, the pattern is fragile: a future change could introduce a variable derived from user input (e.g., a dynamic table name for sharding), and `AssertSqlSafe` would silently accept it because it only checks the final string, not the interpolation safety.
- **Failure scenario**: Future PR adds a `warehouse_id` filter and interpolates `warehouse_table` from a request parameter. `AssertSqlSafe` passes, SQL injection becomes possible.
- **Fix**: Use the existing static query constants (`RECEIVABLES_AGING_DETAIL`, `RECEIVABLES_AGING_SUMMARY`, `PAYABLES_AGING_DETAIL`, `PAYABLES_AGING_SUMMARY`) which are already defined at lines 64-295. The dynamic construction duplicates these constants. Remove the `format!` logic and select the appropriate constant based on `receivables` and whether detail/summary is needed.

---

### [MINOR] mcp.rs: JSON-RPC notifications accepted but not processed or logged
- **Where**: `rust-api/src/mcp.rs:80-82`, `rust-api/src/mcp.rs:102-104`
- **Bug**: The `parse_message` function correctly identifies notifications (requests without `id` field). The endpoint returns `202 ACCEPTED` for both notifications and responses (line 81, 103). Per JSON-RPC 2.0 spec, notifications require no response, so 202 is acceptable. However, the server does not log, validate, or act on notifications (e.g., `notifications/initialized`). If a client sends a malformed notification, it is silently accepted.
- **Failure scenario**: Client sends `{"jsonrpc":"2.0","method":"tools/list"}` (missing `id`). Server returns 202 with empty body. Client expects a response and times out. No server-side log indicates the notification was received.
- **Fix**: At minimum, log notifications at debug level. Consider validating known notification methods (`notifications/initialized`) and returning 400 for unknown methods.

---

### [MINOR] ai_agent.rs: Duplicate error response construction across provider failure paths
- **Where**: `rust-api/src/ai_agent.rs:428-505` (provider config/unavailable/invalid), `rust-api/src/ai_agent.rs:580-606` (second provider call), `rust-api/src/ai_agent.rs:609-635` (final validation)
- **Bug**: Each error path constructs a nearly identical JSON response body with `id`, `provenance`, `status`, `provider`, `model`, `proposals`, `tools_used`, `error_code`. The only differences are the `error_code` string and HTTP status. This duplication increases maintenance burden and risk of drift (e.g., one path forgets `provenance`).
- **Failure scenario**: A new error code is added. Developer updates one path but misses another. Inconsistent error envelopes returned to clients.
- **Fix**: Extract a helper function `build_failure_response(run_id, provider, model, error_code, http_status) -> (StatusCode, Json<Value>)`.

---

### [MINOR] Migration 0037: Downgrade only restores DELETE grant on `idempotency_keys`
- **Where**: `migrations/versions/0037_idempotency_retention_audit.py:148-149`
- **Bug**: The upgrade revokes `DELETE` on `idempotency_keys` from the runtime role (line 121-122). The downgrade restores only `GRANT DELETE ON TABLE public.idempotency_keys TO runtime_role`. If previous migrations had granted other privileges (INSERT, UPDATE, TRUNCATE, REFERENCES) that were also revoked by this or earlier migrations, the downgrade leaves the runtime role with fewer privileges than before 0037.
- **Failure scenario**: Operator rolls back migration 0037. Runtime role loses INSERT/UPDATE on `idempotency_keys` (if those were revoked in 0037 or a prior migration). Subsequent idempotency key creation fails.
- **Fix**: Document in migration comment that downgrade only restores the specific privilege revoked by this migration. Or, in downgrade, re-grant the full expected privilege set for the runtime role (SELECT, INSERT, UPDATE).

---

### [MINOR] finance_reports.rs: Page size clamp allows 500, default is 100 — potential DoS via large pages
- **Where**: `rust-api/src/finance_reports.rs:359` (`page_size.clamp(1, 500)`)
- **Bug**: The `default_page_size` constant is 100 (line 28), but the clamp allows up to 500 rows per page. The aging queries use `LIMIT $3 OFFSET $4` without a `FOR SHARE` or cursor-based pagination. A malicious or buggy client requesting `page_size=500` with many pages could cause large result sets and memory pressure.
- **Failure scenario**: Attacker requests `page_size=500&page=100` on a tenant with 50,000 invoices. Query returns 500 rows but offset 49,500 requires scanning 50,000 rows. Repeated requests consume CPU/IO.
- **Fix**: Reduce clamp maximum to 200 (or match default 100), or implement cursor-based pagination for large offsets.

---

## Additional Observations (Not Findings)

1. **Trial balance validation is correct**: The trial balance query validates `debit_total = credit_total` per currency using `SELECT $1::numeric = $2::numeric` (line 648-660). This uses exact NUMERIC comparison, avoiding float issues.

2. **Idempotency handling is sound**: `domain::claim_idempotency` uses `FOR UPDATE` locking and hash comparison. `complete_idempotency` updates the key atomically. The `IdempotencyResult::Replay` path correctly returns the prior response.

3. **AI boundary enforcement**: The MCP endpoint and AI agent both route through `ai_tools::execute_read_tool`, which validates the tool name, arguments, and caller permissions. The `SET ROLE arima_ai_read` (when `use_ai_role=true`) enforces column-limited grants at the database level. The `deny_unknown_fields` on `SupplierSearchArgs` prevents extra arguments like `tenant_id`.

4. **RLS and role attributes**: Migrations 0037, 0038, 0039 correctly enable `FORCE ROW LEVEL SECURITY` on new audit tables. The AI read role is created with `NOINHERIT NOBYPASSRLS` (migration 0039, lines 52-58). The verification script (`verify-runtime-security.sql`) comprehensively checks role attributes, grants, and effective membership.

5. **SHA-256 hex encoding**: `domain::sha256_hex` uses `{:02x}` per byte (line 18), producing zero-padded 64-char lowercase digests. This matches the project's non-negotiable constraint.

6. **REPEATABLE READ isolation**: `finance_reports.rs` correctly sets `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` before any data access (line 42), ensuring detail and summary queries see the same snapshot.
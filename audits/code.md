# Code audit — ARIMA ERP platform
## Summary: 2 critical · 3 major · 6 minor  (tests: pass)

---

### [CRITICAL] AI tools: Audit and query run in separate transactions when `ai_pool` is configured
- Where: `rust-api/src/ai_tools.rs:170-208`
- Bug: When a separate AI database pool (`ai_pool`) is configured, `execute_read_tool` opens two independent transactions: one on the main pool (`tx`) for authorization and audit logging, and another on `ai_pool` (`ai_tx`) for the supplier query. The query executes and commits on `ai_tx` **before** the audit is written to `tx`. If the audit commit fails (deadlock, connection loss, constraint violation), the read has already succeeded and committed on the AI pool, but no audit record exists.
- Failure scenario: `ARIMA_AI_DATABASE_URL` is set (separate AI read role). Caller with `procurement.suppliers.read` permission invokes `procurement.search_suppliers` via MCP endpoint. The supplier query runs on `ai_tx`, returns rows, and `ai_tx.commit()` succeeds. Then `domain::audit()` on `tx` fails (e.g., transient deadlock). The function returns `Err(StatusCode::SERVICE_UNAVAILABLE)`. The caller receives an error, but the supplier data was read and the transaction committed on the AI pool — with **no audit trail**.
- Fix: Run the query and audit in a single transaction. Options:
  1. If `ai_pool` is configured, use it for **both** the query and audit (requires audit table grants on AI role).
  2. Keep main pool for audit, but execute the query on the main pool with `SET ROLE arima_ai_read` before the query and `RESET ROLE` after (requires main pool user to have `SET ROLE` privilege on AI role).
  3. Use a single connection from `ai_pool` for both operations if the AI role has audit write grants.
  The cleanest fix per least-privilege: option 2 — stay on main pool, `SET ROLE` to AI read role for the SELECT only.

---

### [CRITICAL] Migration lineage test expects wrong head revision
- Where: `tests/test_migration_lineage.py:51`
- Bug: The test asserts `heads == ["0038_outbox_dead_letter_replay"]` but migration `0039_ai_read_role` exists with `down_revision = "0038_outbox_dead_letter_replay"`. The actual Alembic head is `0039_ai_read_role`.
- Failure scenario: Running `pytest tests/test_migration_lineage.py::test_alembic_lineage_has_one_head_at_expected_revision` fails with `AssertionError: unexpected Alembic heads: ['0039_ai_read_role']`. This test would have caught the drift if it ran in CI.
- Fix: Update the assertion to `heads == ["0039_ai_read_role"]` and add the 0039 link to the chain assertions (after line 62).

---

### [MAJOR] finance_reports.rs: SQL injection risk pattern with `format!` + `AssertSqlSafe`
- Where: `rust-api/src/finance_reports.rs:125-184, 210-257`
- Bug: The `aging_report` function builds two large SQL strings using `format!` with table names, column names, and a subquery fragment interpolated directly, then wraps them in `sqlx::AssertSqlSafe`. While the interpolated values currently come from hardcoded match arms (not user input), this pattern is fragile:
  - `advance_allocation_expression(false)` returns a correlated subquery referencing outer-query columns `i.tenant_id` and `i.id`.
  - Table/column identifiers (`invoice_table`, `allocation_table`, `party_column`, etc.) are interpolated without quoting.
  - A future refactor that makes any of these dynamic (e.g., from config or user input) would introduce SQL injection. `AssertSqlSafe` provides zero runtime protection — it only asserts the caller believes the string is safe.
- Failure scenario: A future change adds a `report_type` parameter that selects table names from a HashMap. An attacker-controlled key could inject `sales_invoices; DROP TABLE users; --`.
- Fix: Refactor to use separate query functions per report type, or use `sqlx::query` with fully static SQL strings. If dynamic identifiers are truly needed, validate them against an allowlist and use `format!` only on validated constants, not on the subquery fragment. Move the payables advance allocation into a CTE or lateral join instead of string interpolation.

---

### [MAJOR] finance_reports.rs: Unnecessary database round-trip for `as_of` date
- Where: `rust-api/src/finance_reports.rs:305-317` (also in `trial_balance` at lines 443-456)
- Bug: After running the detail and summary queries, the code executes `SELECT COALESCE($1::date,CURRENT_DATE)::text` to fetch the report date as text. This value is already available from `query.as_of` (or `CURRENT_DATE` as fallback) in the application layer.
- Failure scenario: Under high load, this extra round-trip adds latency and consumes a transaction slot unnecessarily. No correctness issue, but violates "bound external calls" and "thin handlers" standards.
- Fix: Compute `as_of` in Rust: `let as_of = query.as_of.unwrap_or_else(|| chrono::Utc::now().date_naive().to_string());` — or keep the SQL call but only if the database's `CURRENT_DATE` (session timezone) must be authoritative. If so, document why.

---

### [MAJOR] Migration 0039: Conditional DO block executes statements independently; partial failure leaves inconsistent grants
- Where: `migrations/versions/0039_ai_read_role_least_privilege.py:28-41, 44-60`
- Bug: `_conditional_sql` wraps multiple `EXECUTE` statements in a single `DO $$ ... END $$;` block. If one `GRANT` fails (e.g., table doesn't exist yet, or column list mismatch), subsequent `EXECUTE` statements still run. The migration reports success but grants are partially applied.
- Failure scenario: Running migration 0039 on a database where `suppliers` table exists but `is_active` column was renamed. The first `GRANT USAGE ON SCHEMA` succeeds, the second `GRANT SELECT (id, code, name, is_active)` fails with "column is_active does not exist". The DO block completes (PL/pgSQL exception not raised), migration marks as applied. The AI read role has schema usage but no table grants.
- Fix: Either:
  1. Split into separate `op.execute()` calls so each fails the migration on error, or
  2. Wrap the DO block in `BEGIN ... EXCEPTION WHEN OTHERS THEN RAISE; END;` to propagate errors.
  Option 1 is simpler and aligns with Alembic's per-statement transaction behavior.

---

### [MINOR] ai_tools.rs: Redundant validation — `deny_unknown_fields` + manual check
- Where: `rust-api/src/ai_tools.rs:12-16, 104-112`
- Bug: `SupplierSearchArgs` has `#[serde(deny_unknown_fields)]` which rejects extra fields during deserialization. `validate_tool_call` then manually attempts deserialization again to check validity. This duplicates work and could diverge if the struct changes.
- Failure scenario: Not a correctness bug, but maintenance risk. If `SupplierSearchArgs` gains a new optional field, `deny_unknown_fields` still rejects unknown keys, but the manual validation logic might need updating.
- Fix: Remove `validate_tool_call` and rely on `serde_json::from_value::<SupplierSearchArgs>(call.arguments.clone())` in `execute_read_tool` (line 126-127) which already does the same check. Keep the length/emptiness check on `query` there.

---

### [MINOR] Migration 0037/0038: `_runtime_identifier()` panics on missing env var with unclear message
- Where: `migrations/versions/0037_idempotency_retention_audit.py:87-91`, `migrations/versions/0038_outbox_dead_letter_replay.py:274-278`
- Bug: `_runtime_identifier()` calls `std::env::var("ARIMA_DB_RUNTIME_USER")` and raises `RuntimeError` if unset. The error message says "is required for the retention/replay migration" but doesn't indicate this is an Alembic environment requirement.
- Failure scenario: Developer runs `alembic upgrade head` locally without `.devcontainer/.env` sourced. Migration fails with `RuntimeError: ARIMA_DB_RUNTIME_USER is required for the retention migration` — unclear whether this is a code bug or env setup issue.
- Fix: Improve error message: `"ARIMA_DB_RUNTIME_USER environment variable must be set (run 'source .devcontainer/.env' or export it)"`. Or use `op.get_context().config.get_main_option("runtime_user")` via Alembic config.

---

### [MINOR] finance_reports.rs: Correlated subquery in payables advance allocation may be inefficient
- Where: `rust-api/src/finance_reports.rs:65-66`
- Bug: The payables `advance_allocation_expression` returns a correlated subquery referencing `i.tenant_id` and `i.id` from the outer `invoice_allocations` CTE. This executes once per invoice row.
- Failure scenario: Tenant with 10,000+ posted supplier invoices. The aging report runs the subquery 10,000 times, causing high CPU and slow response.
- Fix: Rewrite as a lateral join or pre-aggregated CTE:
  ```sql
  LEFT JOIN LATERAL (
      SELECT COALESCE(SUM(aa.amount),0) AS advance_amount
      FROM supplier_advance_allocations aa
      JOIN journal_entries aj ON aj.tenant_id=aa.tenant_id AND aj.id=aa.journal_id
      WHERE aa.tenant_id = i.tenant_id
        AND aa.invoice_id = i.id
        AND aj.status = 'POSTED'
        AND aj.effective_date <= COALESCE($2::date, CURRENT_DATE)
  ) adv ON true
  ```
  Then reference `adv.advance_amount` in the outstanding calculation.

---

### [MINOR] Migration 0039: AI read role default name differs from bootstrap env var
- Where: `migrations/versions/0039_ai_read_role_least_privilege.py:17-18` vs `scripts/db/bootstrap-roles.sql:9, 62-63`
- Bug: Migration defaults to `arima_ai_read` if `ARIMA_DB_AI_READ_USER` is unset. Bootstrap script requires `ARIMA_DB_AI_READ_USER` env var and uses it for role creation. If the env var is set to a custom name (e.g., `arima_ai_read_staging`), the migration's default is ignored (it reads the env var), but the conditional SQL uses the raw role name in string literals — if the role name contains special characters, the `_ai_read_literal` escaping handles single quotes but not other SQL injection vectors in role names.
- Failure scenario: `ARIMA_DB_AI_READ_USER=arima_ai_read' OR '1'='1` — the `_ai_read_literal` escapes single quotes, so this becomes `'arima_ai_read'' OR ''1''=''1'` which is safe for the `pg_roles` check, but the `format!` in `_conditional_sql` interpolates the quoted identifier directly into `GRANT ... TO {ai_read_role}` where `ai_read_role` is the quoted identifier. Since `quote()` produces a valid Postgres identifier, injection is not possible. Low risk.
- Fix: Document that `ARIMA_DB_AI_READ_USER` must be set and match bootstrap. Remove the default fallback to avoid drift.

---

### [MINOR] mcp.rs: JSON-RPC error responses use HTTP 200 OK (spec-compliant but inconsistent with other handlers)
- Where: `rust-api/src/mcp.rs:171-175`
- Bug: The MCP endpoint returns `StatusCode::OK` for both successful and error JSON-RPC responses (per JSON-RPC 2.0 spec). Other API handlers return appropriate HTTP status codes (400, 401, 403, 503). This inconsistency complicates monitoring/alerting on HTTP status codes.
- Failure scenario: Load balancer health checks or alerting on 5xx errors won't catch MCP tool execution failures (they appear as 200 OK with JSON-RPC error payload).
- Fix: Document this as intentional per JSON-RPC spec. Add a comment: `# JSON-RPC 2.0 requires 200 OK for all responses; errors are in the JSON body.` Consider adding a custom header `X-JSONRPC-Error: true` for observability.

---

### [MINOR] finance_reports.rs: `as_of` query uses `CURRENT_DATE` which depends on session timezone
- Where: `rust-api/src/finance_reports.rs:149, 182, 232, 305, 372, 408, 444`
- Bug: Multiple queries use `COALESCE($2::date, CURRENT_DATE)` where `CURRENT_DATE` evaluates to the database session's timezone (typically UTC). If the application server and database have different timezone settings, or if a session `SET TIMEZONE` is active, the report date boundary shifts.
- Failure scenario: Database session timezone is `America/New_York`. Report requested at 2026-12-22 23:00 UTC. `CURRENT_DATE` returns 2026-12-22 in NY but 2026-12-23 in UTC. Invoices created at 2026-12-23 00:30 UTC are incorrectly included/excluded.
- Fix: Use `CURRENT_DATE AT TIME ZONE 'UTC'` or ensure the session timezone is always UTC (set via `SET TIME ZONE 'UTC'` at connection init). The `set_tenant` function could also set timezone. Document the assumption.

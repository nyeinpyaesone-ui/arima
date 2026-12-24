# Code audit — ARIMA (phase 4 expert QA, code reviewer)

## Summary: 1 critical · 5 major · 5 minor  (tests: not executed — static review only)

Scope: changed set of `ef7f48d..81c4ea6` (HEAD `81c4ea6`, merge on local `main`, unpushed), as
described by `.ship/context/2bd72b84433c/4-qa.yml` (`changed_files`, `repo_map`,
`phase_inputs` empty) and the delivery history in `.git/logs/HEAD`. Reviewed for gaps and
mismatched parts: missing wiring, incomplete behavior, code/config/contract/docs mismatches,
broken edge cases and stale references.

Method limitation (disclosed, not a finding): this session had no shell/Code Mode `bash` tool,
so `git -C … diff --name-status ef7f48d..81c4ea6` could not be executed. The exact 123-file
list was reconstructed from the context pack (truncated after 11 entries), the reflog commit
history and the prior audits in `.ship/audits/` and `audits/`; each finding below is anchored
in a file that is in the pack's changed set (or in the contract it directly governs). No
cargo/pytest/compose/database command was run, and no source file was modified.

Spot-verified with no finding: migration lineage is a single head (`tests/test_migration_lineage.py:51`,
head `0036_ai_least_privilege`); `api/openapi.yaml` has 166 operations and 166 `x-arima-status`
markers (2 contract-only, `/api/v1/accounts` GET/POST at lines 79-124); the AGENTS "no MCP
endpoint wired" claim matches `main.rs` (no `/mcp` route; only `/api/v1/ai/agent/runs*`).

---

### [CRITICAL] Customer-receipt posting always fails: settlement header query reads `approval_status` from a table that has no such column
- Where: `rust-api/src/settlement.rs:207` (header SELECT), `rust-api/src/settlement.rs:245-246`
  (supplier-only approval gate), `migrations/versions/0035_ap_payment_controls.py:77`
  (`approval_status` added only to `supplier_payments`).
- Bug: `post_settlement` builds one `SELECT … approval_status … FROM {table}` for both
  settlement kinds. `customer_receipts` never received an `approval_status` column (grep of
  all migrations finds it only in `0035` on `supplier_payments`), so the query for the
  receipt path fails with SQLSTATE 42703 before the `if table == "supplier_payments"` gate is
  reached. The error is swallowed by `Err(_) =>` and reported as 503.
- Failure scenario: `POST /api/v1/finance/customer-receipts/{receipt_id}/post` with a valid
  DRAFT receipt, Idempotency-Key and allocation body →
  `column "approval_status" does not exist` → `503 {"detail":"settlement document unavailable"}`.
  Every customer-receipt posting is broken through the API; the supplier-payment path works
  because `0035` added the column there. `settlement.rs` has only a decimal unit test
  (`settlement.rs:530-548`), so nothing covers this.
- Fix: build the select list per branch (`approval_status` only when `!receipt`), or add the
  column to `customer_receipts` if the control is intended there; add a DB-backed test for
  both post routes.

### [MAJOR] AI supplier-search query references `tenant_id`, which the least-privilege AI role cannot SELECT
- Where: `rust-api/src/ai_tools.rs:184` and `rust-api/src/ai_tools.rs:202`
  (`WHERE tenant_id=$1`), vs `scripts/db/grant-runtime-privileges.sql:54` and
  `migrations/versions/0036_ai_least_privilege.py:72`
  (`GRANT SELECT (id, code, name, is_active) ON suppliers`).
- Bug: PostgreSQL requires SELECT on every column referenced by a query, including columns in
  `WHERE`, but the `arima_ai` role is granted only `id, code, name, is_active`. The query
  filters on `tenant_id`. Tenant scoping is already enforced by forced RLS on `suppliers`
  (`migrations/versions/0007_procurement_core.py:121-128`), which is why the AI-role tests
  read suppliers without a tenant predicate (`tests/test_tenant_rls.py:1109`, `:1258`).
- Failure scenario: set `ARIMA_DB_AI_URL` (`main.rs:300-311`; documented at
  `docs/operations/environment-variables.md:35`), then run an AI request that calls
  `procurement.search_suppliers`. `execute_read_tool` opens `ai_tx` as `arima_ai`
  (`ai_tools.rs:173-180`) → `permission denied for table suppliers` (42501) → 503
  SERVICE_UNAVAILABLE; `ai_agent` finalizes the run as FAILED `tool_execution_failed`
  (`ai_agent.rs:549-573`). The tool works only when the AI pool is unset and the query runs
  as the broad runtime role.
- Fix: drop the redundant `tenant_id=$1` predicate (keep `set_tenant` + forced RLS), or grant
  `tenant_id` and update the least-privilege contract and verifier; add a DB test that runs
  `execute_read_tool` with a real `arima_ai` pool.

### [MAJOR] Auto-approve overrides recorded rejections and the dual-approval requirement
- Where: `rust-api/src/ap_payment_controls.rs:617-626` (auto branch) evaluated before
  `:646-652` (rejected/approval counts), `:255-256` (both rule flags accepted independently).
- Bug: `recompute_approval_status` returns APPROVED as soon as the matching rule (or the
  no-rule default at `:613-616`, which is `auto=true`) has `auto_approve`, without looking at
  REJECTED votes or the required approval count.
- Failure scenario: a tenant with no approval rule and a DRAFT supplier payment; an approver
  calls `POST /finance/supplier-payments/{id}/reject`. A REJECTED row is inserted, then
  recompute sets `approval_status='APPROVED'` and the response is
  `{"decision":"REJECTED","approval_status":"APPROVED"}`; `settlement.rs:247` then allows the
  payment to post. Separately, create a rule with `requires_dual_approval=true` and
  `auto_approve=true`: one approval sets APPROVED with `approved_count = 1 < needed = 2`.
- Fix: evaluate rejections first and never auto-approve once any decision exists; reject the
  dual+auto combination at rule creation (or document and enforce a precedence); add DB tests
  for reject-with-auto-rule and dual+auto.

### [MAJOR] Hold/release-hold API contract cannot express the `reason` the handler requires
- Where: `api/openapi.yaml:1184` and `api/openapi.yaml:1218` reference `ApprovalVoteRequest`
  (`api/openapi.yaml:3774-3780`: only `comment`, `additionalProperties: false`), vs
  `rust-api/src/ap_payment_controls.rs:40-43` (`HoldInput { reason }`) and `:689-695`
  (400 when reason is empty).
- Bug: the documented request body for hold has no `reason` field, and strict clients cannot
  send one because extra properties are forbidden; release-hold ignores its body but still
  requires a JSON body via `Json<HoldInput>`.
- Failure scenario: a client generated from the contract sends
  `POST /finance/supplier-payments/{id}/hold` with `{"comment":"duplicate vendor"}` → the
  handler sees `reason = None` → `400 "hold reason is required (1-1000 chars)"`. The only
  working request violates the published schema.
- Fix: add a `HoldRequest` schema with a required `reason`, reference it for hold, and give
  release-hold an optional/empty body or a dedicated schema; align the extractors.

### [MAJOR] Aging and trial-balance reports read multiple snapshots in one READ COMMITTED transaction
- Where: `rust-api/src/finance_reports.rs:20-35` (`begin_report` never sets an isolation
  level), `:121-174` (detail query then summary query), `:263-317` (trial-balance account
  rows then currency totals).
- Bug: each statement in READ COMMITTED gets a new snapshot, so a single report can mix
  pre- and post-commit data.
- Failure scenario: tenant has one POSTED invoice with outstanding 100; between the detail
  query (`:121-140`) and the summary query (`:161-174`) a customer receipt allocation is
  posted and committed. The response then contains `invoices[0].outstanding = "100.0000"`
  while `totals_by_currency[0].total = "0.0000"` for the same `as_of`. Trial balance can
  likewise list account activity that is absent from `totals_by_currency`.
- Fix: `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY` immediately after
  `pool.begin()` in `begin_report` (before `set_tenant`), and cover it with a concurrent-write
  test.

### [MAJOR] Budget/cycle-count mediator migration hardcodes `arima_runtime` instead of the configured runtime role
- Where: `migrations/versions/0034_budget_cycle_mediators.py:228`
  (`GRANT EXECUTE … TO arima_runtime`).
- Bug: the runtime role name is configuration (`ARIMA_DB_RUNTIME_USER`), and sibling
  migrations read it (`0027_idempotency_retention.py:70-74`,
  `0029_stock_reconciliation_repair.py:126-132`). `0034` hardcodes the default name.
- Failure scenario: deploy with `ARIMA_DB_RUNTIME_USER=arima_app` (supported per
  `docs/operations/environment-variables.md:26` and
  `docs/operations/pre-deployment-runbook.md:30-40`) and no `arima_runtime` role →
  `GRANT EXECUTE … TO arima_runtime` raises `role "arima_runtime" does not exist` and
  `alembic upgrade head` aborts at `0034`. If `arima_runtime` exists but is not the runtime
  identity, the app role lacks EXECUTE and the mediated budget/cycle-count endpoints return
  503.
- Fix: reuse an env-driven identifier helper (fail closed when unset), as `0027`/`0029` do.

---

### [MINOR] `supplier_payments.approved_by` is never populated; non-DRAFT recompute returns a payment status as approval status
- Where: `rust-api/src/ap_payment_controls.rs:653-660` (sets `approved_at` only),
  `:609-611` (`return Ok(status)` where `status` is `supplier_payments.status`).
- Condition: after a dual approval the row is `approval_status='APPROVED', approved_at=now(),
  approved_by=NULL`; any report or future consumer of the approver sees NULL. If
  `recompute_approval_status` is ever called on a POSTED payment it returns `"POSTED"` as the
  approval status.
- Fix: pass the deciding approver and set `approved_by`; return a distinct value/error for
  non-DRAFT rows.

### [MINOR] Vendor bank-detail verification is not wired end-to-end
- Where: `rust-api/src/ap_payment_controls.rs:931-1141`, `migrations/versions/0035_ap_payment_controls.py:100-144`.
- Condition: no code inserts into `ap_vendor_bank_detail_changes` (whole-repo grep shows only
  SELECT/UPDATE in the module plus migration/grants/tests), the VERIFIED decision is not
  consumed by any payment path, and `bank_account_id` references the company's treasury
  `bank_accounts`, not a vendor bank account. The verify endpoint can only act on rows
  inserted out-of-band and the control protects nothing.
- Fix: add the request/create path and enforce verified details where used, or drop the
  table/endpoints until the design exists.

### [MINOR] Outbox worker contract doc omits `ARIMA_OUTBOX_MAX_IN_FLIGHT` and `ARIMA_OUTBOX_HEALTH_PORT`
- Where: `docs/operations/outbox-worker.md:39-48` vs `rust-api/src/bin/outbox-worker.rs:168`
  and `:470`.
- Condition: both variables are read by the worker (max in-flight default 8, range 1-32;
  health port default 10001), but the doc lists neither and line 48 states "at most eight"
  as if fixed.
- Fix: document both variables and note the concurrency default/range.

### [MINOR] SECURITY DEFINER mediators accept an unvalidated `p_tenant_id` and reset tenant context
- Where: `migrations/versions/0034_budget_cycle_mediators.py:108-114` (also `:141-144`,
  `:173-176`, `:206-209`) vs the context check in
  `migrations/versions/0029_stock_reconciliation_repair.py:37-40`.
- Condition: the functions are executable by the runtime role (`0034:228`) and do
  `set_config('app.tenant_id', p_tenant_id, true)` without checking it against the caller's
  context. Any SQL-injection or future caller passing a request-controlled tenant gains a
  cross-tenant write primitive; `0029` shows the intended guard.
- Fix: add the same context-mismatch guard (or stop resetting context and rely on RLS).

### [MINOR] Pre-deployment runbook's grant/verify step does not provide the AI role the scripts require
- Where: `docs/operations/pre-deployment-runbook.md:28-46` vs
  `scripts/db/grant-runtime-privileges.sql:3,49-54` and
  `scripts/db/verify-runtime-security.sql:4,727-731`.
- Condition: §2 exports only `MIGRATION_DATABASE_URL` and `ARIMA_DB_RUNTIME_USER`, while the
  grant script interpolates `:"ai_user"` unconditionally and the verifier raises when the AI
  role is absent. On a hosted DB without the AI role, following the runbook gives
  `REVOKE … FROM ""` (psql leaves the unset variable empty) or `role "arima_ai" does not
  exist`, and verify fails with `AI role arima_ai does not exist`.
- Fix: export `ARIMA_DB_AI_USER` and provision the role before this step, or make the AI
  block conditional on the role existing (as `0036` does).

Remaining lower-value observations not itemized (cap): `ap_payment_controls.rs:531` maps a
DB error on the duplicate-decision lookup to 409 instead of 503; `:285-291` reports every
insert error as an overlapping-range conflict; `idempotency_key()` (`:106-111`) accepts keys
shorter than the 8-character minimum enforced by `domain::claim_idempotency`, returning 400
labelled "idempotency conflict"; `ai_tools.rs:114` validates `query.len()` in bytes while the
MCP descriptor advertises `maxLength: 120` characters.


## Standards — Standards-axis review of uncommitted changes vs origin/main (0afb535)

Changes reviewed: `rust-api/src/main.rs` (`#[allow(dead_code)] mod db;`), new `rust-api/src/db.rs`, new `.devcontainer/compose.postgres.yml`, new `migrations/versions/0037_example_customer_segment.py`, `.ship/state.yml` (pipeline state, not code).

### Triage summary (this axis only)
- Hard violations (documented-standard breaches): 3
- Judgement calls (baseline Fowler smells / risks): 5
- Tooling (fmt/clippy): not re-run — skipped per instructions (already enforced). `#[allow(dead_code)] mod db;` is the sanctioned not-yet-wired pattern (AGENTS.md), so clippy `-D warnings` should pass.
- Spec axis: not merged — no spec was available for these changes (per task scope); this review covers documented standards only.

### [HARD] 0037 adds a second Alembic head, breaking the lineage test
- Where: `migrations/versions/0037_example_customer_segment.py:13` (`down_revision = "0036_ai_least_privilege"`); enforced by `tests/test_migration_lineage.py:51`.
- Standard breached: AGENTS.md implementation quick map — "add a new Alembic revision (single parent…)"; `tests/test_migration_lineage.py:51` asserts `heads == ["0036_ai_least_privilege"]`.
- Bug: `0037` points its `down_revision` at `0036` and nothing references `0037`, so `0037` becomes a second head.
- Failure scenario: `pytest tests/test_migration_lineage.py` → `assert heads == ["0036_ai_least_privilege"]` fails with `unexpected Alembic heads: ['0036_ai_least_privilege', '0037_example_customer_segment']`.
- Fix: remove `0037` from the authoritative lineage, or advance the expected head (a product decision; an "example" table in prod schema is itself questionable — see speculative generality below).

### [HARD] 0037 enables RLS but does not FORCE it
- Where: `migrations/versions/0037_example_customer_segment.py:48`.
- Standard breached: AGENTS.md quick map — "Tenant-owned tables require tenant keys, forced RLS…"; every sibling migration pairs `ENABLE ROW LEVEL SECURITY` with `FORCE ROW LEVEL SECURITY` (e.g. `0035_ap_payment_controls.py:147-148`, `0024_ai_agent_runs.py:68-69`); `scripts/db/verify-runtime-security.sql:15-39` raises when `relforcerowsecurity` is false.
- Bug: only `ALTER TABLE customer_segments ENABLE ROW LEVEL SECURITY`; no `FORCE`.
- Failure scenario: `scripts/db/verify-runtime-security.sql` (run via `tests/test_tenant_rls.py`) raises `tenant-owned table customer_segments must ENABLE and FORCE ROW LEVEL SECURITY`; the table owner can bypass RLS.
- Fix: add `op.execute("ALTER TABLE public.customer_segments FORCE ROW LEVEL SECURITY")` after line 48.

### [HARD] Second Compose file contradicts the documented stack rule
- Where: `.devcontainer/compose.postgres.yml:24` (`services:`).
- Standard breached: AGENTS.md:60 — "the only Compose file is `.devcontainer/compose.yaml`"; AGENTS.md:15 — "no new service, broker, frontend build tree, or second migration system without an accepted ADR."
- Bug: a new standalone Compose file (a second PostgreSQL service) is added outside `.devcontainer/compose.yaml`.
- Fix: fold into the existing `.devcontainer/compose.yaml`, or remove it / obtain an accepted ADR.

### Judgement calls (baseline smells — not hard violations)
1. **Duplicated Code** — `rust-api/src/db.rs:30-35` `connect_pool` duplicates `rust-api/src/main.rs:297-300` pool construction (`max_connections(10)`, `acquire_timeout(Duration::from_secs(5))`, `connect_lazy`); `db.rs:19` `DEFAULT_MAX_CONNECTIONS = 10` duplicates `main.rs:53` `DATABASE_MAX_CONNECTIONS = 10`. Acknowledged scaffolding (`db.rs` module doc: "the composition root owns pool creation inline today"), and `#[allow(dead_code)]` + tests is the sanctioned not-yet-wired pattern — but the same logic now lives in two places.
2. **Inconsistent empty-URL validation** — `db.rs:39-48` `primary_database_url()` returns `Ok("")` when the env var is set but empty; `main.rs:289-295` rejects an empty URL with `InvalidInput`. Callers using the helper get a deferred sqlx parse error instead of a clear config error.
3. **Test-only data race (env mutation)** — `db.rs:62-96` tests mutate `std::env` via `unsafe` (`remove_var`/`set_var`), a global-process race under Rust's default parallel test execution.
4. **Speculative Generality** — `0037` adds an "example" `customer_segments` table to the authoritative migration lineage (schema for an unneeded feature); captured concretely in hard violation #1.
5. **Middle Man / pass-through wrapper** — `db.rs` is a thin wrapper around `PgPoolOptions` with no callers; registered via `#[allow(dead_code)] mod db;` at `main.rs:11-12`. Sanctioned scaffolding, not a violation.

### Notes
- `.ship/state.yml` is pipeline state (AGENTS.md: `.ship/` holds pipeline artifacts, not application code) — out of scope for coding standards.
- No spec axis merged: no spec was available for these changes (per task scope).

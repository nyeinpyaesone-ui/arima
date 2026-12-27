# Code audit — ARIMA (phase 4 expert QA)
## Summary: 0 critical · 0 major · 0 minor  (tests: not executed — static review only)

## Scope

Changed files reviewed:
`rust-api/src/domain.rs` (new), `rust-api/src/procurement/mod.rs`, `rust-api/src/procurement/goods_receipts.rs`, `rust-api/src/procurement/purchase_orders.rs`, `rust-api/src/procurement/suppliers.rs`, `rust-api/src/inventory.rs`, `rust-api/src/stock_ops.rs`, `rust-api/src/org_inventory_setup.rs`, `rust-api/src/operations.rs`, `rust-api/src/commerce.rs`, `rust-api/src/collections.rs`, `rust-api/src/fulfillment/mod.rs`, `rust-api/src/finance.rs`, `rust-api/src/finance_ops.rs`, `rust-api/src/finance_reports.rs`, `rust-api/src/finance_statement_reports.rs`, `rust-api/src/finance_integrity.rs`, `rust-api/src/invoice_posting.rs`, `rust-api/src/settlement.rs`, `rust-api/src/credit.rs`, `rust-api/src/supplier_advances.rs`, `rust-api/src/treasury.rs`, `rust-api/src/budget.rs`, `rust-api/src/ap_payment_controls.rs`, `rust-api/src/pos.rs`, `rust-api/src/pos_close.rs`, `rust-api/src/ai_agent.rs`, plus `migrations/versions/0036_ai_least_privilege.py`, `scripts/db/bootstrap-roles.sql`, `scripts/db/grant-runtime-privileges.sql`, `scripts/db/verify-runtime-security.sql`, `api/openapi.yaml`, `AGENTS.md`, `docs/operations/environment-variables.md`, `tests/test_tenant_rls.py`.

Note: `rust-api/src/ai_tools.rs` and `rust-api/src/erp_extensions.rs` are in the commit but listed as intentionally-out-of-scope scaffolding (`#[allow(dead_code)]` MCP scaffolding / `erp_extensions::begin` kept deliberately); they were checked where they intersect the changed helpers.

## Controls verified — no finding

| # | Check | Result |
|---|-------|--------|
| 1 | `domain::error_response` signature / mapping (domain.rs:95-97) | Correct: thin `pub(crate)` wrapper over `contract::error_response` (contract.rs:149-151), byte-identical behavior `(status, error_json(status, detail)).into_response()`. Detail is `&'static str`; all call sites pass string literals. No status-code or detail-string change vs. the previous local `contract::error_response(...)` wrappers. |
| 2 | `domain::begin_tenant` BEGIN + set_tenant order + error mapping (domain.rs:101-113) | Correct: `pool.begin()` first, then `set_tenant` (transaction-local `set_config('app.tenant_id', ...)`); both errors mapped to `StatusCode::SERVICE_UNAVAILABLE`. On `set_tenant` failure the `Transaction` is dropped without commit, so sqlx rolls it back — no leaked transaction or partial tenant state. |
| 3 | Every deleted local helper repointed; no orphaned `fn error(`/`fn begin(`/`fn begin_tenant(` definitions | Confirmed via grep: remaining definitions are only `fulfillment/mod.rs:42` `fn error` and `fulfillment/mod.rs:67` `fn begin` (intentional thin delegating wrappers → `domain::error_response`/`domain::begin_tenant`), `erp_extensions.rs:33` `async fn begin` (intentionally kept, returns `Response`), and the new `domain.rs:101` `begin_tenant`. No other local `error`/`begin`/`begin_tenant` definitions remain. |
| 4 | No dangling calls to deleted local helpers | Confirmed: all `error(` calls resolve to `domain::error_response(...)` or to fulfillment's `super::error` (via `use super::{..., begin, error, ...}` in returns.rs:16, shipment.rs:16). All `begin(` calls are `pool.begin()` method calls or `begin(&pool, ...)` to fulfillment's/erp_extensions' own helper. No unqualified dangling references. |
| 5 | No orphaned `begin(` calls without `domain::` prefix | All remaining manual `pool.begin()` + `set_tenant` sequences are deliberate (see observation below) and type-correct; none are broken by the refactor. |
| 6 | `authorize`/`authorized` extraction — no dangling references | `domain::authorize` / `domain::authorize_in_transaction` are defined in domain.rs:32-80 and called from all changed modules (operations.rs:51/99, commerce.rs, treasury.rs, inventory.rs, etc.). `finance_statement_reports.rs:21` `authorized` wraps `domain::authorize` then `domain::authorize_in_transaction` — intact, no dangling symbol. |
| 7 | `begin_tenant` call-site types (`&PgPool`) | Verified at each call site: `pool` is `&PgPool` everywhere (e.g. operations.rs:55 `&pool`, finance_ops.rs:158 `pool: &'a PgPool` via `InvoiceCreate`, ai_agent.rs:228 `pool: &PgPool`, fulfillment/mod.rs:71 `pool: &PgPool`). No type mismatch. |
| 8 | Unused imports after helper deletion | Spot-checked the most likely candidates (`finance.rs`: `Response` used at line 62 `-> Result<..., Response>`, `IdempotencyResult` used at lines 208+; `ap_payment_controls.rs`: `Response` and `IdempotencyResult` both used). `domain` is imported and used in every module calling `domain::*`. No confirmed unused import. |
| 9 | Behavior of idempotency / tenant scoping / audit | Unchanged by this refactor: `claim_idempotency`/`complete_idempotency`/`audit` in domain.rs were not modified; `begin_tenant` sets the same transaction-local `app.tenant_id` as the previous inline `set_tenant` calls. |

## Findings

None. The refactor is behavior-preserving: `domain::error_response` delegates to the identical `contract::error_response`, and `domain::begin_tenant` reproduces the exact `pool.begin()` → `set_tenant` → `SERVICE_UNAVAILABLE` mapping that each module previously inlined. No wrong output, crash, or data-loss scenario can be constructed from the changed code.

### Observation (not a finding — behaviorally correct)

A few modules were only partially migrated: `finance.rs` (local `set_tenant` at line 90, manual `pool.begin()` at lines 138/185/265/305/389/505/554/687/737) and `ap_payment_controls.rs` (local `set_tenant` at line 83, manual `pool.begin()` at lines 235/329/441/696/824/939/1025), plus `erp_extensions::begin` (line 33) and `finance_statement_reports::authorized` (lines 26-32) still inline `pool.begin()` + `domain::set_tenant` instead of calling `domain::begin_tenant`. These are byte-for-byte behaviorally identical to `domain::begin_tenant` (same error mapping, same tenant scoping), so they introduce no correctness defect; they are simply duplicated logic the refactor was intended to consolidate. If the team wishes to complete the extraction, replacing these with `domain::begin_tenant` would remove the duplication with zero behavior change.

## Evidence method

- Read `rust-api/src/domain.rs` in full (new home for `error_response` + `begin_tenant`).
- Read `rust-api/src/contract.rs:149-151` (`error_response`) to confirm the delegation target is identical.
- Grep across `rust-api/src` for: `fn (error|begin|begin_tenant)`, `domain::(error_response|begin_tenant)`, `contract::error_response`, `\.begin\(\)`/`set_tenant(`, `authorized\b`, and import blocks of `finance.rs` / `ap_payment_controls.rs`.
- Read `rust-api/src/fulfillment/mod.rs`, `fulfillment/returns.rs`, `fulfillment/shipment.rs` to confirm the intentional wrappers and `super::` delegation.
- Read `rust-api/src/erp_extensions.rs:1-70` (kept `begin`) and `rust-api/src/finance_statement_reports.rs:21-36` (`authorized`) to confirm the partially-migrated modules are behaviorally identical to `domain::begin_tenant`.
- Verified `begin_tenant` call-site types at `finance_ops.rs:158`, `ai_agent.rs:228`, `operations.rs:55`, `fulfillment/mod.rs:71`.

Static review only: `cargo fmt` / `cargo clippy` / `cargo check` were not executed locally (no database/toolchain execution available in this session); findings are grounded in direct source reading rather than compiler output.

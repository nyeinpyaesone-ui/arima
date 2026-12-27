# Security audit — ARIMA (phase 4 expert QA)
## Summary: 0 critical · 0 major · 0 minor — clean diff

## Scope
Commit f23d57c8e2b4254be4995dd2df39ddbaeb465f69 ("refactor: extract shared error_response and begin_tenant helpers into domain"). Changed files reviewed (scope-limited, not whole repo):

- rust-api/src/domain.rs (NEW: domain::error_response + domain::begin_tenant)
- rust-api/src/procurement/mod.rs
- rust-api/src/procurement/goods_receipts.rs
- rust-api/src/procurement/purchase_orders.rs
- rust-api/src/procurement/suppliers.rs
- rust-api/src/inventory.rs
- rust-api/src/stock_ops.rs
- rust-api/src/org_inventory_setup.rs
- rust-api/src/operations.rs
- rust-api/src/commerce.rs
- rust-api/src/collections.rs
- rust-api/src/fulfillment/mod.rs
- rust-api/src/finance.rs
- rust-api/src/finance_ops.rs
- rust-api/src/finance_reports.rs
- rust-api/src/finance_statement_reports.rs
- rust-api/src/finance_integrity.rs
- rust-api/src/invoice_posting.rs
- rust-api/src/settlement.rs
- rust-api/src/credit.rs
- rust-api/src/supplier_advances.rs
- rust-api/src/treasury.rs
- rust-api/src/budget.rs
- rust-api/src/ap_payment_controls.rs
- rust-api/src/pos.rs
- rust-api/src/pos_close.rs
- rust-api/src/ai_agent.rs
- rust-api/src/contract.rs (unchanged, referenced)
- rust-api/src/erp_extensions.rs (referenced)
- migrations/versions/0036_ai_least_privilege.py
- scripts/db/bootstrap-roles.sql
- scripts/db/grant-runtime-privileges.sql
- scripts/db/verify-runtime-security.sql
- api/openapi.yaml
- AGENTS.md
- docs/operations/environment-variables.md
- tests/test_tenant_rls.py

## Reviewed for
authn/authz, injection, SSRF, secret handling, untrusted-data boundary, tenant isolation, financial-data protection.

## Controls verified — no finding

1. **Authorization behavior preserved.** Every repointed call site keeps the full flow: `domain::authorize(&headers, &pool, permission)` → `domain::begin_tenant(&pool, principal.tenant_id)` → `domain::authorize_in_transaction(&headers, &mut tx, permission)`. Confirmed at representative sites: supplier_advances.rs:96-112, invoice_posting.rs:193-215, operations.rs:55/162, collections.rs:176+, stock_ops.rs:105+, treasury.rs:106+, budget.rs:92+, org_inventory_setup.rs:78+, procurement/*:32+. Modules that intentionally retain local `principal`/`set_tenant` (finance.rs:58/90, ap_payment_controls.rs:51/83) still authorize before begin. `idempotency_key` variants, `principal`/`actor` auth flows, and `erp_extensions::begin` (distinct Response detail) were intentionally left alone and remain authorized via `domain::authorize` (erp_extensions.rs:49-57).

2. **set_tenant remains transaction-local on every begin path.** `domain::set_tenant` (domain.rs:82-91) executes `SELECT set_config('app.tenant_id', $1, true)` — the `true` flag is `is_local`, i.e. `SET LOCAL`, scoped to the transaction. Raw `pool.begin()` sites that diverge only because they need `SERIALIZABLE` isolation (treasury.rs:497/503-507, credit.rs:217/223-228, finance_integrity.rs:26/32-40, inventory.rs:1622/1628-1634, ap_payment_controls.rs:235+) all follow with `domain::set_tenant(&mut tx, ..., true)` before any data access. Test-only `pool.begin().unwrap()` sites in domain.rs:229/243/257 and inventory.rs:1830/1971 set tenant explicitly; they are not production paths.

3. **No new unwrap/expect on untrusted input or production paths introduced by repointing.** The only `unwrap`/`expect`/`unreachable!` in production-adjacent code are pre-existing and either in tests (domain.rs tests, inventory.rs tests, ai_agent.rs:910 test) or in contract.rs/auth.rs test helpers. Repointed call sites use `match ... { Ok(t) => t, Err(s) => return domain::error_response(...) }` — no silent failures.

4. **No dead code / no shadowing with different semantics.** Remaining local helpers are actively used delegating wrappers, not dead code: fulfillment/mod.rs `error`/`begin` (lines 42, 67) delegate to `domain::error_response`/`domain::begin_tenant`; finance.rs/ap_payment_controls.rs `principal`/`set_tenant`/`audit` are intentionally retained per scope; erp_extensions.rs `begin`/`actor`/`actor_in_tx` retain distinct `Response`-typed errors. `contract::error_response` (contract.rs:149) remains used by main.rs (not extracted, intentional). No differently-named helper with different semantics shadows `domain::error_response`/`domain::begin_tenant`.

5. **Behavior-preserving arguments.** `domain::error_response(status, detail)` is a thin pass-through to `contract::error_response` (domain.rs:95-97). Call-site detail strings unchanged (e.g. "database unavailable", "authorization failed", "Idempotency-Key required", "idempotency conflict"). `domain::begin_tenant(pool, tenant)` callers pass `principal.tenant_id` (authorized principal) or a caller-supplied tenant that is itself derived from an authorized principal and re-validated via `authorize_in_transaction` inside `finance_ops::create_invoice` (finance_ops.rs:158-166, called with `tenant: p.tenant_id` at lines 448/521).

6. **No security-relevant import changes.** `domain` module items (`error_response` `pub(crate)`, `begin_tenant`/`set_tenant`/`authorize`/`authorize_in_transaction`/`audit`/`claim_idempotency`/`complete_idempotency` `pub`) are all already imported as `crate::domain` in repointed modules; no newly exposed items, no unused imports introduced by the extraction.

7. **Tenant isolation / NUMERIC / SQLx parameterization unchanged.** The refactor touches only HTTP error/transaction boilerplate helpers; no SQL strings, no `SqlSafeStr`/`AssertSqlSafe` usage, no `NUMERIC`→float changes, no dynamic SQL. Webhook/billing (outbox idempotency, `X-Arima-Delivery-Token` HS256, idempotency keys in `domain.rs:131-181`) untouched.

8. **DB security scripts unchanged in substance.** `verify-runtime-security.sql`, `grant-runtime-privileges.sql`, `bootstrap-roles.sql` and `tests/test_tenant_rls.py` were reviewed; no grant/RLS/privilege reduction in this diff.

## Evidence method
- Read `rust-api/src/domain.rs` in full (new shared helpers: `error_response`, `begin_tenant`, `set_tenant`, `authorize`, `authorize_in_transaction`, `claim_idempotency`, `complete_idempotency`, `audit`).
- Grepped all changed `*.rs` for `pool.begin()`, `contract::error_response`, `domain::begin_tenant`, `domain::error_response`, `domain::set_tenant`, `fn principal`, `fn set_tenant`, `fn actor`, `fn begin`, `fn error`, `unwrap`, `expect`, `unreachable`.
- Read representative call sites across finance.rs, finance_ops.rs, inventory.rs, treasury.rs, credit.rs, finance_integrity.rs, ap_payment_controls.rs, supplier_advances.rs, invoice_posting.rs, erp_extensions.rs, fulfillment/mod.rs, ai_agent.rs.
- Confirmed every production `pool.begin()` is paired with `set_config(..., true)` (transaction-local `SET LOCAL`) before any tenant-scoped query.
- Did not execute live services or exploit any system; all checks read-only against the committed diff.
- Verified zero new secrets, tokens, or PII in logs/URLs/client bundles; no SSRF surface added (no new server-side fetchers).
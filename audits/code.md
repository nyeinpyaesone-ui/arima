# Code audit — arima

## Summary: 0 critical · 0 major · 0 minor (tests: not executed — static review only)

No correctness bugs were found in the static review of the block-by-block diff
(`ef7f48d4f6a5ca74ca6347d683cf8d9ed8e9cc84..HEAD`, HEAD `7dbf1e8dbc9716919503ebdf5964966327e23fdb`).
All previously-verified fixes are present at HEAD.

### Verified fixes (reconciled with `audits/verified.md`)
- **`rust-api/src/ap_payment_controls.rs:496-528,555-563`** — `recompute_approval_status` now counts `REJECTED` before auto-approve, returns/stores `REJECTED`, and sets `approved_by=$2, approved_at=now()` on both auto and manual approval paths.
- **`rust-api/src/finance_reports.rs:20-39`** — `begin_report` issues `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` before `domain::set_tenant`; aging and `trial_balance` run under one snapshot; bucket boundaries consistent; `as_of` bind errors `22007` → 400.

### Supabase/hosted-project migration retirement (not a finding)
- `docs/software/operations/api-agent-integration.md:15` documents that the hosted project's tenant-claim hook (`20261201181859_arima_tenant_claim_hook`), RLS auto-enable ACL hardening (`20261206000100_harden_rls_auto_enable_acl`), and foreign-table API revocation (`20261210045833_revoke_api_access_to_foreign_table`) migrations "are no longer tracked in this repository; do not recreate or reapply already-applied migrations against the hosted project". No live code/workflow references `.github/fixtures/`.

### Scope reviewed
- `rust-api/src/*` (finance, finance_ops, finance_reports, finance_integrity, ap_payment_controls, settlement, invoice_posting, treasury, budget, collections, credit, supplier_advances, inventory, stock_ops, org_inventory_setup, procurement/, fulfillment/, pos, pos_close, commerce, operations, erp_extensions, ai_agent, ai_tools, auth, domain, db, validation, main)
- `app/` Python parity, `migrations/versions/`, `api/openapi.yaml`, `web/app.js`

### Key patterns confirmed correct
- Route surface: 24 module routers nested under `/api/v1` via `main.rs:269-296`; no duplicate method+path collisions.
- Tenant scope: `set_config('app.tenant_id',$1,true)` / `domain::set_tenant` before every query; `require_database` / `require_idempotency_key` / `claim_idempotency_or_replay` patterns consistent.
- Journal direction: debit/credit balances verified correct across settlement, invoice, and journal integrity checks.
- Idempotency: `INSERT ON CONFLICT` + `FOR UPDATE` replay in `domain::claim_idempotency`; `complete_idempotency` called after audit write.
- Error mapping: all handlers map DB errors to appropriate HTTP status codes (400, 401, 403, 409, 422, 409, 503); no `unwrap()` / `expect()` on production paths.
- No `unreachable!()` in production Rust code paths.

### Files inspected (no findings)
- `rust-api/src/settlement.rs` — approval gate, allocation sums, journal direction all correct.
- `rust-api/src/invoice_posting.rs` — three-way match, tax validation, journal lines correct.
- `rust-api/src/finance_ops.rs` — invoice creation with source validation, line-total check correct.
- `rust-api/src/ap_payment_controls.rs` — `vote_on_payment` dedupe per (approver,payment,decision); `create_approval_rule` maps DB errors to conflict (minor fragility but no concrete repro path).
- `rust-api/src/pos_close.rs` — cash reconciliation, session closing correct.
- `rust-api/src/stock_ops.rs` — transfer/adjourn posting, movement creation correct.
- `rust-api/src/finance_integrity.rs` — read-only integrity verification, correct.
- `app/auth.py` — JWT verify, tenant claim, `_nested_claim` rejecting `user_metadata` consistent with Rust.
- `app/finance.py` — JournalLineCreate validates exactly-one-of-debit/credit, precision 4 decimals.
- `docs/software/operations/api-agent-integration.md:15` — Supabase retirement documented.
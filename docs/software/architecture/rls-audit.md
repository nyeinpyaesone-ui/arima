# RLS and runtime role audit

- Audit date: 2026-12-15
- Scope: historical baseline for the canonical `public` PostgreSQL schema at Alembic head
  `0028_ai_provenance`, covering `arima_runtime`, `arima_outbox_worker`, and
  `arima_migrator`. This dated snapshot is not current-head qualification evidence.
- Current AI-role extension: migration `0036_ai_least_privilege` adds `arima_ai`; migration `0038_ai_inventory_search_tool` extends the grant set to `inventory_items`. The current `scripts/db/verify-runtime-security.sql` now verifies the AI role's exact column-SELECT grants on `suppliers(id, tenant_id, code, name, is_active)` and `inventory_items(id, tenant_id, sku, name, base_uom, is_active)`, no other table/column/sequence/function access, and no activatable role memberships. Runtime tool execution independently attests the connected role and fails closed. Exact-head CI evidence is pending; do not treat this historical snapshot as proof of hosted DB grants.
- Related decision: [ADR-013: single `public` schema](adr/ADR-013-schema-per-domain.md)
- Artifacts:
  - `scripts/db/bootstrap-roles.sql` (role provisioning requirements)
  - `scripts/db/grant-runtime-privileges.sql` (runtime grants/revokes)
  - `scripts/db/verify-runtime-security.sql` (role/ACL/function assertions)
  - `scripts/qualification/rls-audit.sql` (catalog-driven RLS/policy coverage assertions)

## Verification environment and commands

Executed against a disposable local PostgreSQL 18.7 database (`arima_test`) at Alembic head
`0028_ai_provenance`, after applying the full migration lineage and runtime grants. The local
disposable roles were aligned with the bootstrap contract (`arima_runtime` and
`arima_outbox_worker` `LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`;
`arima_migrator` present with the same non-privileged/no-bypass attributes). CI provisions
these roles from scratch in `.github/workflows/arima-core-qualification.yml`.

Commands run (all passed):

```bash
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator \
  psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/db/grant-runtime-privileges.sql
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator \
  psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/db/verify-runtime-security.sql
ARIMA_DB_RUNTIME_USER=arima_runtime ARIMA_DB_MIGRATOR_USER=arima_migrator \
  psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/qualification/rls-audit.sql
```

The RLS audit output:

```text
DO
 tenant_owned_tables | forced_rls_tables | tenant_policies | tenant_predicated_policies | rls_audit_ok
---------------------+-------------------+-----------------+----------------------------+--------------
                  67 |                67 |              67 |                         67 | t
```

No deployed staging/production database was accessed. Identity-provider `auth` schema/RLS is outside this `public` business-schema audit.

## Role and privilege evidence

| Check | Result |
|---|---|
| `arima_runtime` is login, non-superuser, `NOBYPASSRLS`, `NOCREATEDB`, `NOCREATEROLE`, `NOINHERIT` | Pass |
| Runtime role owns no protected relation, schema or routine | Pass |
| Runtime role has no effective membership/SET into privileged roles (including outbox worker) | Pass |
| `arima_migrator` is non-superuser, `NOBYPASSRLS`, non-owner-bypass attributes as checked | Pass |
| Runtime cannot update/delete `audit_events` or `stock_movements`, cannot insert/update/delete `stock_balances` (table and column privileges) | Pass |
| Runtime cannot delete `idempotency_keys` and cannot execute `arima_prune_idempotency_keys(uuid, interval, integer)` | Pass |
| Runtime cannot update/delete `integration_outbox`; cannot claim leases or read metrics functions | Pass |
| `arima_outbox_worker` has no direct table access to `integration_outbox` or `integration_outbox_tenants` | Pass |
| Worker can execute only its granted `arima_outbox_tenant_ids`, `arima_outbox_claim`, `arima_outbox_ack`, `arima_outbox_fail`, `arima_outbox_metrics` functions; runtime cannot read/claim/metrics | Pass |
| `arima_outbox_*` worker functions are `SECURITY DEFINER` with pinned `search_path`; idempotency prune function is `SECURITY DEFINER` with pinned `search_path`, public/worker/runtime EXECUTE revoked | Pass |
| Runtime has `SELECT` only (no `INSERT`/`UPDATE`/`DELETE`/`TRUNCATE`) on global `permissions` catalog | Pass (hardened in this branch) |
| Runtime has no privileges on `alembic_version` | Pass |

## Tenant table and policy coverage

The `public` schema has **70 base tables** in total at this revision:

- **67 tenant-owned tables** have both `ENABLE ROW LEVEL SECURITY` and
  `FORCE ROW LEVEL SECURITY`, and each has one `PERMISSIVE ... ALL` policy
  `tenant_scope_<table>` whose `USING` and `WITH CHECK` expressions both bind the tenant
  column to the transaction-local setting:
  `tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid` (the `tenants` table
  uses `id = ...`). All 67 policies have both `USING` and `WITH CHECK` predicates.
- **1 private registry table** (`integration_outbox_tenants`) intentionally has no RLS:
  it is global worker metadata, all direct ACLs for PUBLIC, `arima_runtime` and
  `arima_outbox_worker` are revoked (including TRUNCATE/REFERENCES/TRIGGER), and access is
  only through the pinned-`search_path` `SECURITY DEFINER` outbox functions.
- **2 non-tenant global tables**:
  - `permissions`: global permission reference catalog seeded by migrations; runtime has
    `SELECT` only after this audit hardened the blanket grant.
  - `alembic_version`: migration metadata; all runtime privileges revoked.

Tenant-owned table groups (all 67 verified):

- **Platform/identity/audit/outbox**: `tenants`, `users`, `user_identities`, `roles`,
  `role_permissions`, `user_roles`, `audit_events`, `idempotency_keys`, `integration_outbox`,
  `ai_agent_runs`.
- **Accounting/treasury/settlement**: `accounts`, `accounting_periods`, `journal_entries`,
  `journal_lines`, `sales_invoices`, `sales_invoice_lines`, `supplier_invoices`,
  `supplier_invoice_lines`, `customer_receipts`, `customer_receipt_allocations`,
  `supplier_payments`, `supplier_payment_allocations`, `supplier_advances`,
  `supplier_advance_allocations`, `bank_accounts`, `bank_statement_lines`,
  `bank_reconciliations`, `bank_reconciliation_lines`.
- **Inventory/procurement/manufacturing**: `warehouses`, `branches`, `branch_warehouses`,
  `inventory_items`, `item_uom_conversions`, `units_of_measure`, `stock_balances`,
  `stock_movements`, `stock_reservations`, `stock_adjustments`, `stock_adjustment_lines`,
  `stock_transfers`, `stock_transfer_lines`, `suppliers`, `purchase_orders`,
  `purchase_order_lines`, `goods_receipts`, `goods_receipt_lines`, `purchase_returns`,
  `purchase_return_lines`, `employees`, `attendance_entries`, `bills_of_material`,
  `bill_of_material_lines`, `work_orders`.
- **Sales/fulfillment/POS/operations**: `customers`, `sales_orders`, `sales_order_lines`,
  `sales_shipments`, `sales_shipment_lines`, `sales_returns`, `sales_return_lines`,
  `operational_documents`, `pos_registers`, `pos_sessions`, `pos_sales`, `pos_sale_lines`,
  `pos_tenders`, `pos_cash_movements`.

## Findings and remediation

1. **Runtime write access to global permission catalog (fixed).**
   `scripts/db/grant-runtime-privileges.sql` granted blanket `SELECT, INSERT, UPDATE, DELETE`
   on all tables, including the tenant-independent `permissions` catalog. The runtime API only
   reads permissions during authorization; permission seeding belongs to Alembic migrations.
   The script now revokes `INSERT, UPDATE, DELETE, TRUNCATE` on `permissions` from the runtime
   role, and `scripts/db/verify-runtime-security.sql` asserts `SELECT` only. Local catalog
   verification confirmed `SELECT = true`, write privileges `false`.
2. **No missing tenant RLS/policies or missing `WITH CHECK`/`USING` predicates.** All 67
   tenant-owned tables pass forced RLS and tenant-predicated policy checks via
   `scripts/qualification/rls-audit.sql`, now wired into the core qualification workflow after
   grants/security verification.
3. **Local disposable role drift (operational note).** The pre-existing local disposable
   roles initially had `INHERIT` and lacked the local `arima_migrator` role; they were aligned
   with the bootstrap contract before establishing the passing evidence above. Environment
   bootstrap/CI must always provision the documented attributes (`NOINHERIT`, non-owner,
   `NOBYPASSRLS`).

## Residual boundaries

- RLS policies are permissive `ALL` policies constrained by tenant predicates; least-privilege
  role grants and forced RLS together enforce isolation. Any future policy change must keep
  both `USING` and `WITH CHECK` and update/qualify the catalog audit script if policy shape
  changes.
- New global (non-tenant) tables require explicit architecture/security review and an update
  to this audit, because catalog coverage only flags tables that have `tenant_id` or are named
  `tenants`.
- Runtime database credentials must remain separate from migration/admin credentials; the API
  process must never connect as the schema owner or migrator.

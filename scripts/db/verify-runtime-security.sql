-- Run as the disposable bootstrap administrator after migrations and grants.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\if :{?runtime_user}
\else
\set runtime_user arima_runtime
\endif
\getenv migrator_user ARIMA_DB_MIGRATOR_USER
\if :{?migrator_user}
\else
\set migrator_user arima_migrator
\endif
\getenv worker_user ARIMA_DB_OUTBOX_USER
\if :{?worker_user}
\else
\set worker_user arima_outbox_worker
\endif

-- EXISTS guarantees exactly one row even when the role is missing or unset,
-- so a drifted or absent runtime role cannot pass vacuously.
SELECT 1 / CASE WHEN EXISTS (
    SELECT 1 FROM pg_roles
    WHERE rolname = :'runtime_user'
      AND rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
      AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
) THEN 1 ELSE 0 END;

SELECT 1 / CASE WHEN count(*) = 64 THEN 1 ELSE 0 END
FROM pg_class
WHERE relkind = 'r'
  AND relnamespace = 'public'::regnamespace
  AND relname = ANY (ARRAY[
    'tenants','users','roles','user_roles','role_permissions','audit_events',
    'idempotency_keys','user_identities','accounts','accounting_periods',
    'journal_entries','journal_lines','warehouses','inventory_items',
    'stock_balances','stock_movements','stock_reservations','suppliers',
    'purchase_orders','purchase_order_lines','goods_receipts','goods_receipt_lines','operational_documents','customers','sales_orders','sales_order_lines','sales_invoices',
    'customer_receipts','customer_receipt_allocations','supplier_invoices','supplier_payments',
    'supplier_payment_allocations','bank_accounts','bank_statement_lines','stock_transfers',
    'stock_adjustments','stock_transfer_lines','stock_adjustment_lines','sales_invoice_lines','supplier_invoice_lines',
    'bank_reconciliations','bank_reconciliation_lines','branch_warehouses','branches','units_of_measure','item_uom_conversions','pos_registers','pos_sessions','pos_sales','pos_sale_lines','pos_tenders','pos_cash_movements','sales_shipments','sales_shipment_lines','sales_returns','sales_return_lines','purchase_returns','purchase_return_lines',
    'employees','attendance_entries','bills_of_material','bill_of_material_lines','work_orders','integration_outbox'
  ])
  AND relrowsecurity
  AND relforcerowsecurity;

SELECT 1 / CASE WHEN
    has_table_privilege(:'runtime_user','public.stock_balances','SELECT')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.audit_events','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.audit_events','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_movements','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_movements','DELETE')
THEN 1 ELSE 0 END;

SELECT 1 / CASE WHEN count(*) = 2 THEN 1 ELSE 0 END
FROM pg_proc
WHERE proname IN ('arima_apply_stock_movement','arima_apply_stock_reservation')
  AND prosecdef
  AND proconfig @> ARRAY['search_path=pg_catalog, pg_temp'];


-- The outbox worker is a dedicated NOBYPASSRLS principal. It has no direct
-- table access; its only cross-tenant surface is the narrowly granted worker API.
-- Emit each outbox ACL predicate separately so a failed qualification identifies
-- the exact privilege drift instead of reporting only a division-by-zero error.
SELECT
    (SELECT rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
        AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
     FROM pg_roles WHERE rolname = :'worker_user') AS worker_role_is_least_privilege,
    NOT has_table_privilege(:'worker_user','public.integration_outbox','SELECT') AS worker_cannot_read_outbox,
    NOT has_table_privilege(:'worker_user','public.integration_outbox','UPDATE') AS worker_cannot_update_outbox,
    NOT has_table_privilege(:'worker_user','public.integration_outbox_tenants','SELECT') AS worker_cannot_read_tenant_registry,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT') AS runtime_cannot_read_tenant_registry,
    has_function_privilege(:'worker_user','public.arima_outbox_tenant_ids()','EXECUTE') AS worker_can_list_tenants,
    has_function_privilege(:'worker_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS worker_can_claim,
    has_function_privilege(:'worker_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE') AS worker_can_ack,
    has_function_privilege(:'worker_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE') AS worker_can_fail,
    has_function_privilege(:'worker_user','public.arima_outbox_metrics()','EXECUTE') AS worker_can_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_metrics()','EXECUTE') AS runtime_cannot_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS runtime_cannot_claim;

SELECT 1 / CASE WHEN
    (SELECT rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
        AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
     FROM pg_roles WHERE rolname = :'worker_user')
    AND NOT has_table_privilege(:'worker_user','public.integration_outbox','SELECT')
    AND NOT has_table_privilege(:'worker_user','public.integration_outbox','UPDATE')
    AND NOT has_table_privilege(:'worker_user','public.integration_outbox_tenants','SELECT')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT')
    AND has_function_privilege(:'worker_user','public.arima_outbox_tenant_ids()','EXECUTE')
    AND has_function_privilege(:'worker_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND has_function_privilege(:'worker_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND has_function_privilege(:'worker_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND has_function_privilege(:'worker_user','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
THEN 1 ELSE 0 END;

-- Alembic ownership must not confer an RLS bypass to the migration principal.
SELECT 1 / CASE WHEN EXISTS (
    SELECT 1 FROM pg_roles
    WHERE rolname = :'migrator_user'
      AND rolsuper = false
      AND rolbypassrls = false
      AND rolcreatedb = false
      AND rolcreaterole = false
      AND rolinherit = false
) THEN 1 ELSE 0 END;

-- Run as the disposable bootstrap administrator after migrations and grants.
\getenv runtime_user ARIMA_DB_RUNTIME_USER

SELECT 1 / CASE WHEN rolsuper = false AND rolbypassrls = false AND rolcanlogin = true AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false THEN 1 ELSE 0 END
FROM pg_roles WHERE rolname = :'runtime_user';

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

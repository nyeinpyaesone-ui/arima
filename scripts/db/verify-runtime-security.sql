-- Run as the disposable bootstrap administrator after migrations and grants.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\getenv migrator_user ARIMA_DB_MIGRATOR_USER

SELECT 1 / CASE WHEN rolsuper = false AND rolbypassrls = false AND rolcanlogin = true AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false THEN 1 ELSE 0 END
FROM pg_roles WHERE rolname = :'runtime_user';

-- Every tenant-owned base table must have both RLS enabled and forced.
-- Catalog-driven coverage prevents new tenant tables from silently escaping
-- this qualification (including supplier advances and AI run history).
DO $$
DECLARE
    unprotected_table text;
BEGIN
    SELECT c.relname
      INTO unprotected_table
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
      JOIN pg_attribute a ON a.attrelid = c.oid
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND a.attname = 'tenant_id'
       AND a.attnum > 0
       AND NOT a.attisdropped
       AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity)
     ORDER BY c.relname
     LIMIT 1;

    IF unprotected_table IS NOT NULL THEN
        RAISE EXCEPTION 'tenant-owned table % must ENABLE and FORCE ROW LEVEL SECURITY', unprotected_table;
    END IF;
END;
$$;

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
     FROM pg_roles WHERE rolname = 'arima_outbox_worker') AS worker_role_is_least_privilege,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','SELECT') AS worker_cannot_read_outbox,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','UPDATE') AS worker_cannot_update_outbox,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT') AS worker_cannot_read_tenant_registry,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT') AS runtime_cannot_read_tenant_registry,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_tenant_ids()','EXECUTE') AS worker_can_list_tenants,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS worker_can_claim,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE') AS worker_can_ack,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE') AS worker_can_fail,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_metrics()','EXECUTE') AS worker_can_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_metrics()','EXECUTE') AS runtime_cannot_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS runtime_cannot_claim;

SELECT 1 / CASE WHEN
    (SELECT rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
        AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
     FROM pg_roles WHERE rolname = 'arima_outbox_worker')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','SELECT')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','UPDATE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_tenant_ids()','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_metrics()','EXECUTE')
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

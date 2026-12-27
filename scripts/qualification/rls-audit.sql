-- Catalog-based tenant isolation audit. Run as a database administrator after
-- migrations and runtime grants (see scripts/db/verify-runtime-security.sql for
-- role/ACL checks). This script fails closed if any tenant-owned table lacks
-- forced RLS or a tenant-predicated policy with both USING and WITH CHECK.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\getenv migrator_user ARIMA_DB_MIGRATOR_USER

DO $$
DECLARE
    violation text;
BEGIN
    -- Every public base table with tenant_id (plus the tenants table itself)
    -- must have RLS enabled and forced, except the private outbox registry.
    SELECT format('tenant-owned table %I must ENABLE and FORCE ROW LEVEL SECURITY', c.relname)
      INTO violation
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND (
           EXISTS (
               SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid
                  AND a.attname = 'tenant_id'
                  AND a.attnum > 0
                  AND NOT a.attisdropped
           )
           OR c.relname = 'tenants'
       )
       AND c.relname <> 'integration_outbox_tenants'
       AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity)
     ORDER BY c.relname
     LIMIT 1;
    IF violation IS NOT NULL THEN
        RAISE EXCEPTION '%', violation;
    END IF;

    -- Every tenant-owned table must have at least one policy.
    SELECT format('tenant-owned table %I has no row-level security policy', c.relname)
      INTO violation
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND (
           EXISTS (
               SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid
                  AND a.attname = 'tenant_id'
                  AND a.attnum > 0
                  AND NOT a.attisdropped
           )
           OR c.relname = 'tenants'
       )
       AND c.relname <> 'integration_outbox_tenants'
       AND NOT EXISTS (
           SELECT 1 FROM pg_policies p
            WHERE p.schemaname = 'public'
              AND p.tablename = c.relname
       )
     ORDER BY c.relname
     LIMIT 1;
    IF violation IS NOT NULL THEN
        RAISE EXCEPTION '%', violation;
    END IF;

    -- Every policy must bind both USING and WITH CHECK to the transaction-local
    -- app.tenant_id setting; a policy without either predicate is insufficient.
    SELECT format('policy %I on %I must have tenant-predicated USING and WITH CHECK expressions',
                  p.policyname, p.tablename)
      INTO violation
      FROM pg_policies p
      JOIN pg_class c ON c.relname = p.tablename
      JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = p.schemaname
     WHERE p.schemaname = 'public'
       AND c.relkind IN ('r', 'p')
       AND (
           EXISTS (
               SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid
                  AND a.attname = 'tenant_id'
                  AND a.attnum > 0
                  AND NOT a.attisdropped
           )
           OR c.relname = 'tenants'
       )
       AND c.relname <> 'integration_outbox_tenants'
       AND (
           p.qual IS NULL
           OR p.with_check IS NULL
           OR p.qual NOT LIKE '%app.tenant_id%'
           OR p.with_check NOT LIKE '%app.tenant_id%'
       )
     ORDER BY p.tablename, p.policyname
     LIMIT 1;
    IF violation IS NOT NULL THEN
        RAISE EXCEPTION '%', violation;
    END IF;
END;
$$;

WITH tenant_tables AS (
    SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND (
           EXISTS (
               SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid
                  AND a.attname = 'tenant_id'
                  AND a.attnum > 0
                  AND NOT a.attisdropped
           )
           OR c.relname = 'tenants'
       )
       AND c.relname <> 'integration_outbox_tenants'
)
SELECT
    (SELECT count(*) FROM tenant_tables) AS tenant_owned_tables,
    (SELECT count(*) FROM tenant_tables WHERE relrowsecurity AND relforcerowsecurity) AS forced_rls_tables,
    (SELECT count(*) FROM pg_policies
      WHERE schemaname = 'public'
        AND tablename IN (SELECT relname FROM tenant_tables)) AS tenant_policies,
    (SELECT count(*) FROM pg_policies
      WHERE schemaname = 'public'
        AND tablename IN (SELECT relname FROM tenant_tables)
        AND qual IS NOT NULL
        AND with_check IS NOT NULL
        AND qual LIKE '%app.tenant_id%'
        AND with_check LIKE '%app.tenant_id%') AS tenant_predicated_policies,
    (SELECT count(*) FROM tenant_tables) =
        (SELECT count(*) FROM tenant_tables WHERE relrowsecurity AND relforcerowsecurity)
        AND (SELECT count(*) FROM pg_policies
              WHERE schemaname = 'public'
                AND tablename IN (SELECT relname FROM tenant_tables))
            >= (SELECT count(*) FROM tenant_tables) AS rls_audit_ok;

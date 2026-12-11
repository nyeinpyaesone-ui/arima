-- Test-only stand-in for the Supabase-managed public.arima foreign table.
-- The hosted project owns its own foreign server/table; never deploy this fixture remotely.
CREATE EXTENSION IF NOT EXISTS postgres_fdw;

DO $fixture$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_foreign_server WHERE srvname = 'arima_ci_foreign_server'
    ) THEN
        CREATE SERVER arima_ci_foreign_server
            FOREIGN DATA WRAPPER postgres_fdw
            OPTIONS (host '127.0.0.1', dbname 'postgres', port '54322');
    END IF;
END;
$fixture$;

CREATE FOREIGN TABLE IF NOT EXISTS public.arima (
    id uuid
)
SERVER arima_ci_foreign_server
OPTIONS (schema_name 'public', table_name 'arima');

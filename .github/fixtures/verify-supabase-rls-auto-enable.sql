-- One statement so the Supabase CLI query runner can execute it safely.
-- The DDL event trigger must still enable RLS after ACL hardening.
DO $verification$
DECLARE
    v_rls_enabled boolean;
BEGIN
    EXECUTE 'CREATE TABLE public.__arima_rls_auto_enable_qualification (id bigint PRIMARY KEY)';

    SELECT c.relrowsecurity
      INTO v_rls_enabled
      FROM pg_catalog.pg_class c
      JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relname = '__arima_rls_auto_enable_qualification';

    IF v_rls_enabled IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'ensure_rls did not enable row-level security on a new public table';
    END IF;

    EXECUTE 'DROP TABLE public.__arima_rls_auto_enable_qualification';
END;
$verification$;

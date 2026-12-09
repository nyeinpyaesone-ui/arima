-- Prove that the managed event trigger still applies RLS after its
-- direct EXECUTE privilege has been removed from API roles.
CREATE TABLE public.__arima_rls_auto_enable_qualification (
    id bigint PRIMARY KEY
);

DO $verification$
DECLARE
    v_rls_enabled boolean;
BEGIN
    SELECT c.relrowsecurity
      INTO v_rls_enabled
      FROM pg_catalog.pg_class c
      JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relname = '__arima_rls_auto_enable_qualification';

    IF v_rls_enabled IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'ensure_rls did not enable row-level security on a new public table';
    END IF;
END;
$verification$;

DROP TABLE public.__arima_rls_auto_enable_qualification;

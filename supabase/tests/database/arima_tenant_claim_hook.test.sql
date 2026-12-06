-- Runs against an isolated PostgreSQL database with a mocked Supabase auth.users.
-- The surrounding transaction ensures all fixture rows and role changes are rolled back.
BEGIN;

INSERT INTO auth.users (id)
VALUES ('a1000000-0000-4000-8000-000000000001');

INSERT INTO public.arima_tenant_memberships (auth_user_id, tenant_id, status)
VALUES
    ('a1000000-0000-4000-8000-000000000001',
     'b2000000-0000-4000-8000-000000000002', 'active');

DO $test$
DECLARE
    v_result jsonb;
    v_security_definer boolean;
    v_function_config text[];
BEGIN
    v_result := public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    );
    IF v_result #>> '{claims,tenant_id}' IS DISTINCT FROM 'b2000000-0000-4000-8000-000000000002' THEN
        RAISE EXCEPTION 'active membership was not emitted as tenant_id';
    END IF;
    IF v_result #>> '{claims,sub}' <> 'a1000000-0000-4000-8000-000000000001' THEN
        RAISE EXCEPTION 'hook did not preserve the subject claim';
    END IF;
    RAISE NOTICE 'PASS: selected active membership and subject claims';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"c3000000-0000-4000-8000-000000000003","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        RAISE EXCEPTION 'mismatched subject unexpectedly received a token';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'Invalid access-token hook event' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: subject cannot differ from authenticated user id';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{},"user_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        RAISE EXCEPTION 'user-editable metadata unexpectedly selected a tenant';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'Missing or invalid active tenant selection' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: user_metadata cannot select a tenant';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"c3000000-0000-4000-8000-000000000003"}}}'::jsonb
        );
        RAISE EXCEPTION 'unknown membership unexpectedly received a token';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'No active tenant membership found' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: unknown membership fails closed';

    UPDATE public.arima_tenant_memberships
       SET status = 'suspended'
     WHERE auth_user_id = 'a1000000-0000-4000-8000-000000000001'
       AND tenant_id = 'b2000000-0000-4000-8000-000000000002';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        RAISE EXCEPTION 'suspended membership unexpectedly received a token';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'No active tenant membership found' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: suspended membership fails closed';

    UPDATE public.arima_tenant_memberships
       SET status = 'revoked'
     WHERE auth_user_id = 'a1000000-0000-4000-8000-000000000001'
       AND tenant_id = 'b2000000-0000-4000-8000-000000000002';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        RAISE EXCEPTION 'revoked membership unexpectedly received a token';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'No active tenant membership found' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: revoked membership fails closed';

    BEGIN
        PERFORM public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"not-a-uuid"}}}'::jsonb
        );
        RAISE EXCEPTION 'malformed tenant selection unexpectedly received a token';
    EXCEPTION
        WHEN SQLSTATE 'P0001' THEN
            IF SQLERRM <> 'Missing or invalid active tenant selection' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'PASS: malformed tenant selection fails closed';

    IF has_function_privilege('anon', 'public.custom_access_token_hook(jsonb)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'public.custom_access_token_hook(jsonb)', 'EXECUTE')
       OR has_function_privilege('service_role', 'public.custom_access_token_hook(jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'untrusted API roles can execute the auth hook';
    END IF;
    IF NOT has_function_privilege(
        'supabase_auth_admin', 'public.custom_access_token_hook(jsonb)', 'EXECUTE'
    ) THEN
        RAISE EXCEPTION 'supabase_auth_admin cannot execute the auth hook';
    END IF;

    IF has_table_privilege('anon', 'public.arima_tenant_memberships', 'SELECT')
       OR has_table_privilege('authenticated', 'public.arima_tenant_memberships', 'SELECT')
       OR has_table_privilege('service_role', 'public.arima_tenant_memberships', 'SELECT') THEN
        RAISE EXCEPTION 'untrusted API roles can read the membership projection';
    END IF;
    IF NOT has_table_privilege(
        'supabase_auth_admin', 'public.arima_tenant_memberships', 'SELECT'
    ) THEN
        RAISE EXCEPTION 'supabase_auth_admin cannot read membership projection';
    END IF;
    IF has_table_privilege(
        'supabase_auth_admin', 'public.arima_tenant_memberships', 'INSERT'
    ) OR has_table_privilege(
        'supabase_auth_admin', 'public.arima_tenant_memberships', 'UPDATE'
    ) OR has_table_privilege(
        'supabase_auth_admin', 'public.arima_tenant_memberships', 'DELETE'
    ) THEN
        RAISE EXCEPTION 'supabase_auth_admin can mutate the membership projection';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_class c
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relname = 'arima_tenant_memberships'
          AND c.relrowsecurity
    ) THEN
        RAISE EXCEPTION 'membership projection does not have row-level security enabled';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'arima_tenant_memberships'
          AND policyname = 'arima_auth_hook_read_memberships'
          AND cmd = 'SELECT'
          AND 'supabase_auth_admin' = ANY (roles)
    ) THEN
        RAISE EXCEPTION 'auth-hook read policy is missing';
    END IF;

    SELECT p.prosecdef, p.proconfig
      INTO v_security_definer, v_function_config
      FROM pg_catalog.pg_proc p
     WHERE p.oid = 'public.custom_access_token_hook(jsonb)'::regprocedure;
    IF NOT v_security_definer THEN
        RAISE EXCEPTION 'custom access-token hook must be SECURITY DEFINER';
    END IF;
    IF NOT coalesce(v_function_config @> ARRAY['search_path=""'], false) THEN
        RAISE EXCEPTION 'custom access-token hook must use an empty search_path';
    END IF;
    RAISE NOTICE 'PASS: hook is definer-scoped with an empty search_path';
    RAISE NOTICE 'PASS: membership RLS, hook grants and read-only auth role are restricted';
END;
$test$;

UPDATE public.arima_tenant_memberships
   SET status = 'active'
 WHERE auth_user_id = 'a1000000-0000-4000-8000-000000000001'
   AND tenant_id = 'b2000000-0000-4000-8000-000000000002';

SET LOCAL ROLE supabase_auth_admin;
DO $auth_role_test$
DECLARE
    v_count bigint;
    v_result jsonb;
BEGIN
    SELECT count(*) INTO v_count FROM public.arima_tenant_memberships;
    IF v_count <> 1 THEN
        RAISE EXCEPTION 'supabase_auth_admin cannot read membership through its RLS policy';
    END IF;

    v_result := public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    );
    IF v_result #>> '{claims,tenant_id}' IS DISTINCT FROM 'b2000000-0000-4000-8000-000000000002' THEN
        RAISE EXCEPTION 'supabase_auth_admin cannot invoke the tenant claim hook';
    END IF;
END;
$auth_role_test$;
RESET ROLE;

ROLLBACK;

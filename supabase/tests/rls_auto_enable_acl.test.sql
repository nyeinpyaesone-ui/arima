-- Run with psql against a disposable Supabase-compatible PostgreSQL database
-- after applying the RLS auto-enable ACL migration. This test creates and drops
-- one smoke-test table inside a transaction; no persistent test data remains.

begin;

do $test$
declare
    v_function_oid oid := to_regprocedure('public.rls_auto_enable()');
begin
    if v_function_oid is null then
        raise exception 'public.rls_auto_enable() is missing';
    end if;

    if not exists (
        select 1
          from pg_catalog.pg_proc p
         where p.oid = v_function_oid
           and pg_catalog.pg_get_userbyid(p.proowner) = 'arima_rls_test_owner'
           and p.prosecdef
           and p.proconfig @> array['search_path=pg_catalog']
    ) then
        raise exception 'RLS function owner or SECURITY DEFINER configuration changed';
    end if;

    if has_function_privilege('anon', v_function_oid, 'EXECUTE') then
        raise exception 'anon must not be able to execute public.rls_auto_enable()';
    end if;

    if has_function_privilege('authenticated', v_function_oid, 'EXECUTE') then
        raise exception 'authenticated must not be able to execute public.rls_auto_enable()';
    end if;

    if has_function_privilege('service_role', v_function_oid, 'EXECUTE') then
        raise exception 'service_role must not be able to execute public.rls_auto_enable()';
    end if;

    if not exists (
        select 1
          from pg_catalog.pg_event_trigger e
         where e.evtname = 'ensure_rls'
           and e.evtfoid = v_function_oid
           and e.evtenabled = 'O'
           and pg_catalog.pg_get_userbyid(e.evtowner) = 'arima_rls_test_owner'
    ) then
        raise exception 'ensure_rls must remain enabled, arima_rls_test_owner-owned, and bound to public.rls_auto_enable()';
    end if;
end;
$test$;

create table public.__arima_rls_auto_enable_acl_smoke (
    id bigint primary key
);

do $test$
begin
    if not exists (
        select 1
          from pg_catalog.pg_class c
          join pg_catalog.pg_namespace n on n.oid = c.relnamespace
         where n.nspname = 'public'
           and c.relname = '__arima_rls_auto_enable_acl_smoke'
           and c.relrowsecurity
    ) then
        raise exception 'ensure_rls did not enable RLS on a newly created public table';
    end if;
end;
$test$;

drop table public.__arima_rls_auto_enable_acl_smoke;

rollback;

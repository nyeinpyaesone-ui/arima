-- Restrict the platform-owned RLS event-trigger function to its owner.
-- The ensure_rls event trigger remains enabled and continues to invoke this
-- SECURITY DEFINER function when tables are created in public.
--
-- Apply only after reviewing the target project identity and confirming the
-- event-trigger binding. This migration does not create or replace the
-- platform-owned function or event trigger.

do $migration$
declare
    v_function_oid oid;
    v_trigger_count integer;
    v_function_owner name;
    v_is_security_definer boolean;
    v_function_config text[];
begin
    v_function_oid := to_regprocedure('public.rls_auto_enable()');

    if v_function_oid is null then
        raise exception 'Expected platform function public.rls_auto_enable() is missing';
    end if;

    select pg_catalog.pg_get_userbyid(p.proowner), p.prosecdef, p.proconfig
      into v_function_owner, v_is_security_definer, v_function_config
      from pg_catalog.pg_proc p
     where p.oid = v_function_oid;

    if v_function_owner <> 'postgres'
       or not v_is_security_definer
       or not coalesce(v_function_config @> array['search_path=pg_catalog'], false)
    then
        raise exception 'public.rls_auto_enable() owner/security configuration differs from the reviewed baseline';
    end if;

    select count(*)
      into v_trigger_count
      from pg_catalog.pg_event_trigger e
     where e.evtname = 'ensure_rls'
       and e.evtfoid = v_function_oid
       and e.evtenabled = 'O'
       and pg_catalog.pg_get_userbyid(e.evtowner) = 'postgres';

    if v_trigger_count <> 1 then
        raise exception 'Expected exactly one enabled postgres-owned ensure_rls event trigger bound to public.rls_auto_enable(); found %',
            v_trigger_count;
    end if;

    execute 'revoke all privileges on function public.rls_auto_enable() from public, anon, authenticated, service_role';

    if has_function_privilege('anon', v_function_oid, 'EXECUTE')
       or has_function_privilege('authenticated', v_function_oid, 'EXECUTE')
       or has_function_privilege('service_role', v_function_oid, 'EXECUTE')
    then
        raise exception 'Direct EXECUTE remains granted to an untrusted API role';
    end if;
end;
$migration$;

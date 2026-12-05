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
begin
    v_function_oid := to_regprocedure('public.rls_auto_enable()');

    if v_function_oid is null then
        raise exception 'Expected platform function public.rls_auto_enable() is missing';
    end if;

    select count(*)
      into v_trigger_count
      from pg_catalog.pg_event_trigger
     where evtname = 'ensure_rls'
       and evtfoid = v_function_oid
       and evtenabled = 'O';

    if v_trigger_count <> 1 then
        raise exception 'Expected exactly one enabled ensure_rls event trigger bound to public.rls_auto_enable(); found %',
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

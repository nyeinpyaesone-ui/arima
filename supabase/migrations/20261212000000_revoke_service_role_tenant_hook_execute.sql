-- Remove the broad Supabase service_role grant from the tenant access-token hook.
-- The hook must be executable only by supabase_auth_admin; service_role is reserved
-- for trusted provisioning and must not invoke the token-claim hook directly.
-- Forward-only: restoring service_role execution is not a safe downgrade.

do $migration$
declare
  v_function_oid oid := to_regprocedure('public.custom_access_token_hook(jsonb)');
  v_owner name;
  v_security_definer boolean;
  v_function_config text[];
begin
  if v_function_oid is null then
    raise exception 'Expected public.custom_access_token_hook(jsonb) is missing';
  end if;

  select pg_catalog.pg_get_userbyid(p.proowner), p.prosecdef, p.proconfig
    into v_owner, v_security_definer, v_function_config
    from pg_catalog.pg_proc p
   where p.oid = v_function_oid;

  if v_owner <> 'postgres'
     or not v_security_definer
     or not coalesce(v_function_config @> array['search_path=""'], false) then
    raise exception 'Tenant access-token hook owner/security configuration differs from the reviewed baseline';
  end if;

  execute 'revoke all privileges on function public.custom_access_token_hook(jsonb) from public, anon, authenticated, service_role';
  execute 'grant execute on function public.custom_access_token_hook(jsonb) to supabase_auth_admin';

  if has_function_privilege('anon', v_function_oid, 'EXECUTE')
     or has_function_privilege('authenticated', v_function_oid, 'EXECUTE')
     or has_function_privilege('service_role', v_function_oid, 'EXECUTE') then
    raise exception 'An untrusted API role retains EXECUTE on the tenant access-token hook';
  end if;

  if not has_function_privilege('supabase_auth_admin', v_function_oid, 'EXECUTE') then
    raise exception 'supabase_auth_admin cannot execute the tenant access-token hook';
  end if;
end;
$migration$;

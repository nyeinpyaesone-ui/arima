-- Recovered source for migration version 20261210045833, already recorded as applied
-- in the connected ARIMA Supabase project's migration ledger.
-- The ledger stores version/name, not the original SQL body; this is a guarded,
-- reviewed reconstruction consistent with the observed foreign-table ACL state.
-- Do not manually replay this version against the connected project.

do $migration$
declare
  v_table regclass := to_regclass('public.arima');
  v_role text;
  v_privilege text;
  v_column record;
begin
  if v_table is null
     or not exists (
       select 1
       from information_schema.foreign_tables
       where foreign_table_schema = 'public'
         and foreign_table_name = 'arima'
     ) then
    raise exception 'Expected public.arima foreign table is missing; refusing to apply';
  end if;

  revoke all privileges on table public.arima
    from public, anon, authenticated, service_role;

  for v_column in
    select attname
      from pg_catalog.pg_attribute
     where attrelid = v_table
       and attnum > 0
       and not attisdropped
  loop
    execute format(
      'revoke all privileges (%I) on table public.arima from public, anon, authenticated, service_role',
      v_column.attname
    );
  end loop;

  foreach v_role in array array['anon', 'authenticated', 'service_role'] loop
    foreach v_privilege in array array['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'] loop
      if has_table_privilege(v_role, v_table, v_privilege) then
        raise exception 'Foreign table % retains % privilege for %', v_table, v_privilege, v_role;
      end if;
    end loop;
  end loop;
end;
$migration$;

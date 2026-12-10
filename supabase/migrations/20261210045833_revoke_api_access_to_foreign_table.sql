-- Remove the platform's project-list foreign table from every API role.
-- It is not part of ARIMA's application data model and has no RLS support.
-- Keep owner-only access for controlled database administration.

do $migration$
begin
  if to_regclass('public.arima') is null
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

  if has_table_privilege('anon', 'public.arima', 'select')
     or has_table_privilege('authenticated', 'public.arima', 'select')
     or has_table_privilege('service_role', 'public.arima', 'select') then
    raise exception 'Foreign table API access remains after privilege revocation';
  end if;
end;
$migration$;

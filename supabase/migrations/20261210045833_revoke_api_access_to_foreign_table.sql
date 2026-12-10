-- Reconciled source copy of the migration already recorded on the connected
-- ARIMA Supabase project (gjvzghqblfkvdcedyulv).
--
-- This file restores migration-history parity in source control. The hosted
-- migration is already applied; do not replay it against that project.
-- The guarded block fails closed if the expected foreign table is absent.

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

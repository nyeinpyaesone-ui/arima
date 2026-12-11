-- Supabase-side projection of ARIMA tenant membership.
-- Provisioning is performed only by a trusted server/admin workflow; never by clients.
-- This migration creates the hook and membership projection; Auth hook activation is a separate configuration step.

create table public.arima_tenant_memberships (
    auth_user_id uuid not null references auth.users (id) on delete cascade,
    tenant_id uuid not null,
    status text not null default 'active'
        check (status in ('active', 'suspended', 'revoked')),
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    primary key (auth_user_id, tenant_id)
);

create index arima_tenant_memberships_active_lookup
    on public.arima_tenant_memberships (auth_user_id, tenant_id)
    where status = 'active';

alter table public.arima_tenant_memberships enable row level security;

-- Auth's hook role can read memberships; it cannot provision or mutate them.
revoke all on table public.arima_tenant_memberships from public, anon, authenticated;
grant select on table public.arima_tenant_memberships to supabase_auth_admin;

drop policy if exists arima_auth_hook_read_memberships
    on public.arima_tenant_memberships;
create policy arima_auth_hook_read_memberships
    on public.arima_tenant_memberships
    for select
    to supabase_auth_admin
    using (true);

create or replace function public.custom_access_token_hook(event jsonb)
returns jsonb
language plpgsql
stable
security definer
set search_path = ''
as $function$
declare
    v_auth_user_id uuid;
    v_active_tenant_id uuid;
    v_tenant_id uuid;
    v_claims jsonb;
begin
    if event is null
       or jsonb_typeof(event -> 'user_id') is distinct from 'string'
       or jsonb_typeof(event -> 'claims') is distinct from 'object'
       or event #>> '{claims,sub}' is distinct from event ->> 'user_id'
       or jsonb_typeof(event #> '{claims,app_metadata}') is distinct from 'object'
    then
        raise exception using
            errcode = 'P0001',
            message = 'Invalid access-token hook event';
    end if;

    begin
        v_auth_user_id := (event ->> 'user_id')::uuid;
        v_active_tenant_id :=
            (event #>> '{claims,app_metadata,active_tenant_id}')::uuid;
    exception
        when invalid_text_representation then
            raise exception using
                errcode = 'P0001',
                message = 'Missing or invalid active tenant selection';
    end;

    if v_auth_user_id is null or v_active_tenant_id is null then
        raise exception using
            errcode = 'P0001',
            message = 'Missing or invalid active tenant selection';
    end if;

    select membership.tenant_id
      into v_tenant_id
      from public.arima_tenant_memberships as membership
     where membership.auth_user_id = v_auth_user_id
       and membership.tenant_id = v_active_tenant_id
       and membership.status = 'active';

    if v_tenant_id is null then
        raise exception using
            errcode = 'P0001',
            message = 'No active tenant membership found';
    end if;

    v_claims := jsonb_set(
        event -> 'claims',
        '{tenant_id}',
        to_jsonb(v_tenant_id::text),
        true
    );

    return jsonb_set(event, '{claims}', v_claims, true);
end;
$function$;

grant usage on schema public to supabase_auth_admin;

-- Hook execution only. The SECURITY DEFINER owner reads the projection table.
revoke all on function public.custom_access_token_hook(jsonb)
    from public, anon, authenticated;
grant execute on function public.custom_access_token_hook(jsonb)
    to supabase_auth_admin;

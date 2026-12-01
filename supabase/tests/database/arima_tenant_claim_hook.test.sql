-- Runs against an isolated PostgreSQL test database with mocked Supabase auth.users.
-- The surrounding transaction ensures all fixture rows are rolled back.
begin;

insert into auth.users (id)
values ('a1000000-0000-4000-8000-000000000001');

insert into public.arima_tenant_memberships (auth_user_id, tenant_id, status)
values (
    'a1000000-0000-4000-8000-000000000001',
    'b2000000-0000-4000-8000-000000000002',
    'active'
);

do $test$
declare
    v_result jsonb;
begin
    v_result := public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    );
    if v_result #>> '{claims,tenant_id}' <> 'b2000000-0000-4000-8000-000000000002' then
        raise exception 'active membership was not emitted as tenant_id';
    end if;
    if v_result #>> '{claims,sub}' <> 'a1000000-0000-4000-8000-000000000001' then
        raise exception 'hook did not preserve the subject claim';
    end if;
    raise notice 'PASS: selected active membership and subject claims';

    begin
        perform public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"c3000000-0000-4000-8000-000000000003","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        raise exception 'mismatched subject unexpectedly received a token';
    exception
        when sqlstate 'P0001' then
            if sqlerrm <> 'Invalid access-token hook event' then
                raise;
            end if;
    end;
    raise notice 'PASS: subject cannot differ from authenticated user id';

    update public.arima_tenant_memberships
       set status = 'suspended'
     where auth_user_id = 'a1000000-0000-4000-8000-000000000001'
       and tenant_id = 'b2000000-0000-4000-8000-000000000002';

    begin
        perform public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
        );
        raise exception 'suspended membership unexpectedly received a token';
    exception
        when sqlstate 'P0001' then
            if sqlerrm <> 'No active tenant membership found' then
                raise;
            end if;
    end;
    raise notice 'PASS: suspended membership fails closed';

    begin
        perform public.custom_access_token_hook(
            '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"not-a-uuid"}}}'::jsonb
        );
        raise exception 'malformed tenant selection unexpectedly received a token';
    exception
        when sqlstate 'P0001' then
            if sqlerrm <> 'Missing or invalid active tenant selection' then
                raise;
            end if;
    end;
    raise notice 'PASS: malformed tenant selection fails closed';

    if has_function_privilege(
        'authenticated',
        'public.custom_access_token_hook(jsonb)',
        'EXECUTE'
    ) then
        raise exception 'authenticated role can execute the auth hook';
    end if;
    if has_table_privilege(
        'authenticated',
        'public.arima_tenant_memberships',
        'INSERT'
    ) then
        raise exception 'authenticated role can mutate tenant memberships';
    end if;
    if not has_function_privilege(
        'supabase_auth_admin',
        'public.custom_access_token_hook(jsonb)',
        'EXECUTE'
    ) then
        raise exception 'supabase_auth_admin cannot execute the auth hook';
    end if;
    if not has_table_privilege(
        'supabase_auth_admin',
        'public.arima_tenant_memberships',
        'SELECT'
    ) then
        raise exception 'supabase_auth_admin cannot read membership projection';
    end if;
    raise notice 'PASS: hook and membership privileges are restricted';
end;
$test$;

rollback;

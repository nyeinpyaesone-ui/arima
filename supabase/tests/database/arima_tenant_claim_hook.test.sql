begin;

select plan(5);

-- Isolated fixture only; the transaction is rolled back at the end.
insert into auth.users (id, aud, role, email, raw_app_meta_data, raw_user_meta_data)
values (
    'a1000000-0000-4000-8000-000000000001',
    'authenticated',
    'authenticated',
    'arima-hook-test@example.invalid',
    '{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}'::jsonb,
    '{}'::jsonb
);

insert into public.arima_tenant_memberships (auth_user_id, tenant_id, status)
values (
    'a1000000-0000-4000-8000-000000000001',
    'b2000000-0000-4000-8000-000000000002',
    'active'
);

select is(
    public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    ) #>> '{claims,tenant_id}',
    'b2000000-0000-4000-8000-000000000002',
    'emits only the selected active membership as top-level tenant_id'
);

select is(
    public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    ) #>> '{claims,sub}',
    'a1000000-0000-4000-8000-000000000001',
    'preserves the original subject claim'
);

update public.arima_tenant_memberships
   set status = 'suspended'
 where auth_user_id = 'a1000000-0000-4000-8000-000000000001'
   and tenant_id = 'b2000000-0000-4000-8000-000000000002';

select throws_ok(
    $$select public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"b2000000-0000-4000-8000-000000000002"}}}'::jsonb
    )$$,
    'P0001',
    'No active tenant membership found',
    'rejects suspended membership'
);

select throws_ok(
    $$select public.custom_access_token_hook(
        '{"user_id":"a1000000-0000-4000-8000-000000000001","claims":{"sub":"a1000000-0000-4000-8000-000000000001","app_metadata":{"active_tenant_id":"not-a-uuid"}}}'::jsonb
    )$$,
    'P0001',
    'Missing or invalid active tenant selection',
    'rejects malformed tenant selection'
);

select ok(
    has_function_privilege(
        'supabase_auth_admin',
        'public.custom_access_token_hook(jsonb)',
        'EXECUTE'
    )
    and not has_function_privilege(
        'authenticated',
        'public.custom_access_token_hook(jsonb)',
        'EXECUTE'
    ),
    'grants hook execution only to the Auth hook role, not application users'
);

select * from finish();
rollback;

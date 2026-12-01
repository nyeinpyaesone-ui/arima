# ARIMA Supabase Auth Hook

**Project:** `cbfuumwdwcnkyrlvryvt`  
**Region:** `ap-southeast-1`  
**Purpose:** Supabase Auth issues OIDC access tokens; ARIMA PostgreSQL remains the authority for tenant users, roles, permissions, accounting, inventory, idempotency, and audit.

## Applied database state

Migration `20261201181859_arima_tenant_claim_hook` is applied to the ARIMA Supabase project.

- `public.arima_tenant_memberships` is created with an FK to `auth.users`, tenant UUID, and active/suspended/revoked status.
- RLS is enabled. `anon` and `authenticated` have no table read/write privileges. `supabase_auth_admin` has SELECT only.
- `public.custom_access_token_hook(jsonb)` is restricted to `supabase_auth_admin`; client roles cannot execute it.
- Security advisor returned no findings after the migration.
- A transactional positive-path hook test was executed and rolled back. No test user or membership was retained.

## Required Auth dashboard activation

The SQL function exists, but the Auth hook is not enabled by the database migration. In the Supabase Dashboard for this project:

1. Open Authentication → Hooks.
2. Add a **Custom Access Token** hook.
3. Select the Postgres function `public.custom_access_token_hook`.
4. Save the hook and verify a newly issued access token contains a top-level UUID claim named `tenant_id`.

Do not configure the hook until an administrator has provisioned valid tenant membership rows and selected an active tenant for the user. If the hook is enabled before memberships are provisioned, token issuance intentionally fails closed.

## Trusted tenant provisioning contract

For each real ARIMA user:

1. Create/confirm the Supabase Auth user and obtain its immutable `auth.users.id`.
2. Provision the matching ARIMA tenant/user/external identity/role records in the authoritative ARIMA PostgreSQL database.
3. Insert the corresponding `(auth_user_id, tenant_id, status='active')` row into `public.arima_tenant_memberships` using a trusted administrator/server workflow.
4. Set `app_metadata.active_tenant_id` using a trusted administrator/server workflow. Never accept this value from `user_metadata` or a browser-controlled request.
5. Refresh the user's session so the custom access-token hook issues a new JWT.

The hook validates that the selected tenant is an active membership and emits the top-level `tenant_id` claim. The Rust API must use `ARIMA_OIDC_TENANT_CLAIM=tenant_id`; `.env.example` and the Rust default now match this contract.

## Current data status

At the last verification, `auth.users` contained 0 users and `public.arima_tenant_memberships` contained 0 rows. No tenant UUIDs or external subject mappings were invented or seeded. The Supabase project is an identity-provider projection only; it is not the ARIMA business database.

## Operational constraints

- Never expose the Supabase service-role/secret key to a browser or Vercel client bundle.
- Do not grant `anon` or `authenticated` access to the membership table.
- Keep tenant membership provisioning on a trusted server/admin path.
- Keep finance, inventory, role assignments, audit and idempotency authoritative in ARIMA PostgreSQL.
- Re-run the hook SQL test and Supabase security advisors after any hook or policy change.

# Supabase tenant-claim hook

## Purpose and trust boundary

ARIMA's Rust API requires a top-level, signed UUID claim named `tenant_id`.
Supabase Auth does not issue this claim by default. The migration
`supabase/migrations/20261201181859_arima_tenant_claim_hook.sql` installs a
Custom Access Token Hook function and a Supabase-side membership projection.

The projection is **not** an independently editable client profile. Only a
trusted administrative provisioning service may write
`public.arima_tenant_memberships` and set
`auth.users.raw_app_meta_data.active_tenant_id` using Supabase's Admin Auth
API. Never use `user_metadata`, client-side writes, or an unverified JWT claim
to choose a tenant.

## Membership and token contract

- A membership is keyed by `(auth_user_id, tenant_id)`.
- Only `status = 'active'` memberships may be selected.
- Trusted provisioning sets `app_metadata.active_tenant_id` to one of the
  user's active memberships. This is the explicit active-tenant selection for
  users belonging to multiple tenants.
- The hook validates that selection against the membership projection and
  emits `claims.tenant_id` as a UUID string.
- Missing, malformed, suspended, revoked, or unknown membership fails token
  issuance closed. The hook never falls back to user-editable metadata.
- The hook does not emit permissions. ARIMA continues resolving permissions
  from its own database after verifying issuer, subject, and tenant.

The projection must be synchronized from ARIMA's authoritative tenant
membership/identity administration by a trusted server-side provisioning
workflow. That synchronization workflow is **not implemented by this SQL
migration**. Until it exists and is reconciled, do not enable the hook for
users who need ARIMA access. A successful SQL migration alone is not proof
that the projection contains correct memberships.

## Project identity and installation

The connected ARIMA Supabase project is `gjvzghqblfkvdcedyulv`
(project name `arima`, PostgreSQL 17.12, region `ap-southeast-1`). The
repository's `.env.example` points to the same project. The older
`cbfuumwdwcnkyrlvryvt` reference is historical and is not the currently
connected ARIMA project. This identifies the connected integration target;
it does not by itself approve a production deployment or Rust cutover.

Read-only live reconciliation on 2026-12-22 confirms four migration versions
are recorded as applied:

- `20261201181859_arima_tenant_claim_hook`
- `20261206000100_harden_rls_auto_enable_acl`
- `20261210045833_revoke_api_access_to_foreign_table`
- `20261222002222_revoke_service_role_tenant_hook_execute`

The live `public.arima_tenant_memberships` table exists with RLS enabled
and currently contains zero memberships. The live
`public.custom_access_token_hook(jsonb)` exists, is owned by `postgres`,
is `SECURITY DEFINER`, and uses an empty search path. Its EXECUTE ACL
includes `postgres` and `supabase_auth_admin`; it excludes `PUBLIC`,
`anon`, `authenticated`, and `service_role` (the `service_role` grant was
revoked by `20261222002222_revoke_service_role_tenant_hook_execute.sql`).
The live `public.rls_auto_enable()` is owned by `postgres`, is
`SECURITY DEFINER`, uses `search_path=pg_catalog`, and has EXECUTE only
for `postgres`. The enabled `ensure_rls` event trigger remains bound to
that function and is owned by `postgres`.

Supabase security, performance and health checks completed without current
findings; one informational unused-index notice remains. The connected
project's Auth Dashboard hook-enabled state was not available through the
read-only project tools. The repository config keeps the local hook disabled.
Keep Auth hook activation deferred: the membership table is empty and the
trusted membership provisioning/synchronization workflow is not yet proven.
The remote hook state is **unknown**, not confirmed disabled or enabled.

The connected project already records this migration as applied;
do not replay it or edit its historical SQL file. For any new development or
staging project, first verify the exact project ref and apply the migration
through the reviewed migration workflow. The repository's Supabase CLI
qualification workflow applies the complete migration chain to a fresh local
Supabase database without hosted credentials.

Before enabling the Auth Dashboard hook in any environment:

1. Confirm the target project's URL, issuer, JWKS endpoint and deployment
   environment agree.
2. Implement and qualify trusted membership provisioning/synchronization
   from ARIMA's authoritative tenant and identity records.
3. Provision a test user and active membership through the trusted admin
   workflow. Set that user's `app_metadata.active_tenant_id` to the same
   tenant UUID.
4. In Supabase Dashboard, select **Authentication → Hooks → Custom Access
   Token** and choose `public.custom_access_token_hook`.
5. Issue a fresh access token and verify its signature, issuer, audience,
   subject, expiry, and top-level `tenant_id`. Verify the tenant and
   issuer/subject identity exist in ARIMA's database.
6. Verify missing, invalid, suspended, and revoked membership prevents token
   issuance. Verify clients cannot select or mutate memberships.

The dedicated `Supabase Tenant Hook Qualification` workflow applies this
migration to an isolated PostgreSQL 17 database with a minimal mocked
`auth.users` table and runs the SQL tests. It verifies active membership
claim emission, subject binding, no fallback to `user_metadata`, missing,
malformed, unknown, suspended and revoked membership rejection, function
execution grants, membership RLS and read-only access for
`supabase_auth_admin`. This is a database fixture test only: it does not run
the Supabase Auth runtime, issue a real signed JWT, apply a remote migration,
or verify the trusted provisioning/synchronization service. No remote
application or Auth hook activation is asserted. Do not configure production
until provisioning/synchronization and staging end-to-end tests are complete.

## Rollback

Disable the Custom Access Token Hook in the Supabase Dashboard first. Then
revert the migration in a reviewed development migration. Never drop the
projection table while a deployed hook still depends on it.

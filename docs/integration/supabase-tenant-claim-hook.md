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
migration**. A successful SQL migration alone is not proof that the projection
contains correct memberships. Keep the hook disabled by default. In isolated
staging, enable it only after trusted provisioning is implemented and
reviewed, so staging Auth end-to-end qualification can run. Production must
remain disabled until staging qualification is complete and explicit release
approval is granted.

## Connected project and verified database state

The ARIMA Supabase project is `gjvzghqblfkvdcedyulv` (project name
`arima`, region `ap-southeast-1`, PostgreSQL 17). The historical project
reference `cbfuumwdwcnkyrlvryvt` is not the current target.

Live database inspection on 2026-12-08 confirmed these migration-history
entries:

- `20261201181859` — `arima_tenant_claim_hook`
- `20261206000100` — `harden_rls_auto_enable_acl`

The live `public.arima_tenant_memberships` table exists, has RLS enabled,
and contained zero rows at the time of inspection. This confirms that the
two recorded migrations and the membership projection are present; it does
**not** prove that trusted membership provisioning works or that Supabase
Auth is invoking the hook.

The repository's `supabase/config.toml` intentionally keeps
`[auth.hook.custom_access_token]` disabled. Do not enable it in production
until the trusted provisioning/synchronization workflow and staging Auth
end-to-end checks have passed. Do not blindly replay or push migrations to
production.

## Qualification boundary

The `Supabase Tenant Hook Qualification` workflow applies the tenant-hook
migration to an isolated PostgreSQL 17 fixture with a minimal mocked
`auth.users` table. It tests active membership claim emission, subject
binding, no fallback to `user_metadata`, missing/malformed/unknown/
suspended/revoked membership rejection, function execution grants,
membership RLS, and read-only access for `supabase_auth_admin`.

This fixture does not run the Supabase Auth runtime, issue a real signed JWT,
verify dashboard hook activation, apply remote migrations, or verify the
trusted provisioning/synchronization service. These remain separate release
gates.

Before enabling the hook in an isolated staging project:

1. Implement and review trusted server-side membership provisioning.
2. Apply only the reviewed Supabase migrations to the intended staging
   project after checking its project reference and migration history.
3. Configure **Authentication → Hooks → Custom Access Token** to use
   `public.custom_access_token_hook` in staging.
4. Provision a test user and active membership through the trusted workflow.
   Set `app_metadata.active_tenant_id` to the same tenant UUID.
5. Issue a fresh access token and verify signature, issuer, audience,
   subject, expiry, and top-level `tenant_id`.
6. Verify missing, invalid, suspended, and revoked membership prevents token
   issuance, and clients cannot select or mutate memberships.
7. Verify the tenant and issuer/subject identity exist in ARIMA's database.

Only after staging evidence and explicit release approval should production
hook activation be considered.

## Rollback

Disable the Custom Access Token Hook in the Supabase Dashboard first. Then
revert the migration in a reviewed development/staging migration. Never drop
the projection table while a deployed hook still depends on it.

# Supabase tenant-claim hook

## Purpose and trust boundary

ARIMA's Rust API requires a top-level, signed UUID claim named `tenant_id`.
Supabase Auth does not issue this claim by default. The migration
`supabase/migrations/20261201000100_arima_tenant_claim_hook.sql` installs a
Custom Access Token Hook and a Supabase-side membership projection.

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

## Installation and validation

1. Confirm the Supabase project URL/issuer is the intended ARIMA development
   project and that its active signing key is RS256 or ES256. The current
   repository environment example references project
   `cbfuumwdwcnkyrlvryvt`; do not substitute another connected project.
2. Review and apply this migration only to an isolated Supabase development
   project using the normal reviewed migration workflow.
3. In Supabase Dashboard, select **Authentication → Hooks → Custom Access
   Token** and choose `public.custom_access_token_hook`.
4. Provision a test user and active membership through the trusted admin
   workflow. Set that user's `app_metadata.active_tenant_id` to the same
   tenant UUID.
5. Issue a fresh access token and verify its signature, issuer, audience,
   subject, expiry, and top-level `tenant_id`. Verify that the tenant and
   issuer/subject identity exist in ARIMA's database.
6. Verify missing, invalid, suspended, and revoked membership prevents token
   issuance. Verify clients cannot select or mutate memberships.

The SQL migration is source-controlled only. CI runs its migration and fail-closed authorization tests against an isolated PostgreSQL instance with a minimal mocked Supabase Auth schema; this is not a full Supabase Auth runtime test. It has not been applied to any
remote Supabase project, and the hook has not been enabled. Do not configure
production until the provisioning/synchronization workflow and staging
end-to-end tests are complete.

## Rollback

Disable the Custom Access Token Hook in the Supabase Dashboard first. Then
revert the migration in a reviewed development migration. Never drop the
projection table while a deployed hook still depends on it.

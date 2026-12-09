# ARIMA Supabase Auth Hook

**Purpose:** Supabase Auth issues OIDC access tokens; ARIMA PostgreSQL remains authoritative for tenant users, roles, permissions, accounting, inventory, idempotency, and audit.

## Project identity and deployment status

The connected ARIMA Supabase project is `gjvzghqblfkvdcedyulv`
(project name `arima`, PostgreSQL 17.12, region `ap-southeast-1`), matching
the repository's `.env.example`. The older
`cbfuumwdwcnkyrlvryvt` reference is historical. This confirms the connected
integration target, not a production deployment approval.

Read-only live reconciliation on 2026-12-08 confirms migration versions
`20261201181859_arima_tenant_claim_hook` and
`20261206000100_harden_rls_auto_enable_acl` are recorded as applied.
The membership table exists with RLS enabled and zero rows. The token-hook
function exists with owner `postgres`, `SECURITY DEFINER`, and empty
search_path; EXECUTE is limited to `postgres`, `service_role`, and
`supabase_auth_admin`. The RLS auto-enable function is owned by
`postgres`, has `search_path=pg_catalog`, and EXECUTE only for
`postgres`. The enabled `ensure_rls` event trigger remains bound to it.

The Supabase advisors currently report complete security, performance and
health checks without findings (one informational unused-index notice).
The connected project's Auth Dashboard hook-enabled state was not available
through the read-only project tools. The local `supabase/config.toml` keeps
the hook disabled; this local setting does not prove the remote dashboard
state.

The tenant-hook and RLS ACL workflows validate SQL against disposable
PostgreSQL fixtures only. The Supabase CLI qualification workflow validates
the complete migration chain against a fresh local Supabase database and
does not link to or mutate a hosted project.
## Tenant claim contract

The migration creates `public.arima_tenant_memberships` and the `public.custom_access_token_hook(jsonb)` function.

- A membership is keyed by `(auth_user_id, tenant_id)`.
- Only `status = 'active'` memberships may be selected.
- Trusted provisioning sets `app_metadata.active_tenant_id` to an active membership.
- The hook validates that selection against the membership projection and emits the UUID as a top-level `tenant_id` claim.
- Missing, malformed, suspended, revoked, or unknown membership fails token issuance closed.
- The hook does not emit permissions. ARIMA resolves permissions from its own database after verifying issuer, subject, and tenant.

The projection must be synchronized from ARIMA's authoritative tenant membership/identity administration by a trusted server-side provisioning workflow. That synchronization workflow is not implemented by this SQL migration. Do not enable the hook for ARIMA users until the provisioning workflow and its reconciliation checks are implemented and tested.

## Trusted tenant provisioning contract

For each real ARIMA user:

1. Create/confirm the Supabase Auth user and obtain its immutable `auth.users.id`.
2. Provision the matching ARIMA tenant/user/external identity/role records in authoritative ARIMA PostgreSQL.
3. Insert the corresponding `(auth_user_id, tenant_id, status='active')` row into `public.arima_tenant_memberships` through a trusted administrator/server workflow.
4. Set `app_metadata.active_tenant_id` through a trusted administrator/server workflow. Never accept this value from `user_metadata` or a browser-controlled request.
5. Refresh the user's session so the custom access-token hook issues a new JWT.

The Rust API must use `ARIMA_OIDC_TENANT_CLAIM=tenant_id`. The hook's `app_metadata.active_tenant_id` is trusted input, not the API's emitted tenant claim.

## Installation and validation gates

1. Resolve the canonical project ref from the approved deployment configuration. Verify the project URL, issuer, JWKS endpoint, and signing algorithm belong to that same project.
2. The connected project already records both repository migrations as applied; verify history and catalog state rather than replaying them. For a new development/staging project, apply the migration chain only through the reviewed workflow and validate it before any hosted release.
3. Verify table ownership, RLS, grants, function execution privileges, and the Auth hook role against the actual Supabase Auth runtime.
4. Implement and test trusted membership synchronization from ARIMA's authoritative identity/tenant records.
5. Enable the Custom Access Token Hook only after provisioning is complete; verify a freshly issued token's signature, issuer, audience, subject, expiry, and top-level `tenant_id`.
6. Test missing, invalid, suspended, and revoked membership; verify clients cannot select or mutate memberships.
7. Re-run Supabase security advisors and record the exact project ref, migration version, and test evidence.

## Operational constraints

- Never expose a Supabase service-role/secret key to a browser or Vercel client bundle.
- Do not grant `anon` or `authenticated` access to the membership table.
- Keep tenant membership provisioning on a trusted server/admin path.
- Keep finance, inventory, role assignments, audit, and idempotency authoritative in ARIMA PostgreSQL.
- Do not claim a remote migration or hook activation from local/CI PostgreSQL tests.
- Do not change remote function ACLs or event triggers as part of this hook work without a separately reviewed, isolated qualification.

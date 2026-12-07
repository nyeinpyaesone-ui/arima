# ARIMA Supabase Auth Hook

**Purpose:** Supabase Auth issues OIDC access tokens; ARIMA PostgreSQL remains authoritative for tenant users, roles, permissions, accounting, inventory, idempotency, and audit.

## Project identity and deployment status

The repository currently contains conflicting project references:

- The checked-in `.env.example` references `gjvzghqblfkvdcedyulv`.
- Earlier operational documentation references `cbfuumwdwcnkyrlvryvt`.
- The Supabase project currently visible through the connected integration is `gjvzghqblfkvdcedyulv`, but its presence in that integration does not prove that it is the approved ARIMA deployment target.

**Canonical project identity is unresolved.** Resolve it against the approved deployment environment and its issuer/JWKS configuration before applying migrations, configuring Auth Hooks, changing function ACLs, or provisioning users. Do not silently substitute one project reference for the other.

The migration `supabase/migrations/20261201181859_arima_tenant_claim_hook.sql` and its SQL test are source-controlled. The `Supabase Tenant Hook Qualification` workflow applies the migration and runs the SQL tests against a disposable PostgreSQL fixture. This validates the SQL contract and grants in that fixture only; it does not apply the migration to the connected Supabase project, exercise the real Supabase Auth runtime, issue a real signed JWT, or prove that the dashboard hook is activated. The core Rust qualification applies the Alembic lineage; the separate RLS ACL workflow tests the `rls_auto_enable()` ACL/event-trigger migration against disposable PostgreSQL. No remote application or dashboard hook activation is asserted here.

## Tenant claim contract

The migration creates `public.arima_tenant_memberships` and the `public.custom_access_token_hook(jsonb)` function.

- A membership is keyed by `(auth_user_id, tenant_id)`.
- Only `status = 'active'` memberships may be selected.
- Trusted provisioning sets `app_metadata.active_tenant_id` to an active membership.
- The hook validates that selection against the membership projection and emits the UUID as a top-level `tenant_id` claim.
- Missing, malformed, suspended, revoked, or unknown membership fails token issuance closed.
- The hook does not emit permissions. ARIMA resolves permissions from its own database after verifying issuer, subject, and tenant.

The projection must be synchronized from ARIMA's authoritative tenant membership/identity administration by a trusted server-side provisioning workflow. That synchronization workflow is not implemented by this SQL migration. Do not enable the hook for ARIMA users until the provisioning workflow and its reconciliation checks are implemented and tested. The checked-in `supabase/config.toml` therefore keeps the hook disabled; enabling it without the provisioning workflow makes Supabase-issued tokens fail closed (401) because no `tenant_id` claim is emitted.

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
2. Apply the migration only through the reviewed migration workflow to an isolated development/staging project first.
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

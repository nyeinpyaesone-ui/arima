# ARIMA Supabase Auth Hook

**Connected project:** `gjvzghqblfkvdcedyulv`  
**Region:** `ap-southeast-1`  
**Database:** PostgreSQL 17.12  
**Purpose:** Supabase Auth issues OIDC access tokens; ARIMA PostgreSQL remains authoritative for tenants, users, roles, permissions, accounting, inventory, idempotency, and audit.

## Current connected-project state

The connected project is healthy, but the current read-only inspection found:

- No application tables in the `public` schema.
- No recorded Supabase migrations.
- No `public.arima_tenant_memberships` table or `public.custom_access_token_hook(jsonb)` function installed from the repository migration.
- No Auth users provisioned for ARIMA.
- No verified Custom Access Token Hook activation.

The older project reference `cbfuumwdwcnkyrlvryvt` belongs to a different historical project snapshot. Do not use it as the current ARIMA target.

The repository migration `supabase/migrations/20261201000100_arima_tenant_claim_hook.sql` is source-controlled only. It has not been applied to the currently connected project. Do not infer remote schema state from the presence of SQL files.

## Token and tenant trust contract

The Rust API expects a signed top-level UUID claim named `tenant_id`. The source migration defines a membership projection and a Custom Access Token Hook that:

- accepts only an administrator-controlled `app_metadata.active_tenant_id`;
- verifies that the selected `(auth_user_id, tenant_id)` membership is active;
- emits the validated tenant UUID as top-level `claims.tenant_id`;
- fails token issuance closed for missing, malformed, suspended, revoked, or unknown membership.

The hook does not issue ARIMA permissions. The Rust API resolves the issuer/subject identity, active user and tenant, and permissions from authoritative ARIMA PostgreSQL state.

## Required provisioning boundary

The membership projection must be synchronized from ARIMA's authoritative identity and tenant records by a trusted server-side administrative workflow. That provisioning/synchronization workflow is not implemented by the SQL migration.

Never accept tenant selection from `user_metadata`, a browser-controlled request, or an unverified JWT claim. Never expose a Supabase service-role or secret key to a browser or Vercel client bundle.

## Activation gates

Do not enable the Custom Access Token Hook until all of the following are complete:

1. Confirm the exact project ref and asymmetric signing configuration.
2. Apply the reviewed tenant-hook migration to an isolated development project.
3. Implement trusted membership provisioning and reconciliation from ARIMA PostgreSQL.
4. Test active, suspended, revoked, missing, and malformed membership cases.
5. Verify issuer, audience, signature, subject, expiry, and top-level `tenant_id`.
6. Verify cross-tenant isolation and inactive identity rejection in the Rust API using the non-owner `NOBYPASSRLS` runtime role.
7. Obtain independent review and explicit approval before any live project change.

## Current qualification status

The default `arima` branch currently has no active GitHub Actions workflow under `.github/workflows/`. PR #15 has restored and passed core Compose/PostgreSQL/Python/Rust qualification, including migration, runtime-role and backup/restore checks. It does not execute the Supabase tenant-hook or RLS ACL SQL tests. PR #13 is stacked on PR #15; its RLS ACL SQL is source-only until the stacked exact-head fixture test passes. The core workflow uses `scripts/qualification/test-supabase-rls-auto-enable-acl.sh` to build a disposable PostgreSQL fixture, apply the migration, verify the ACL and event-trigger behavior, and drop the fixture database. Do not describe those SQL assets as CI-executed or Supabase Auth-runtime-qualified until a dedicated exact-head Supabase SQL test job proves that coverage.

The separate `public.rls_auto_enable()` SECURITY DEFINER ACL findings on the connected project are tracked in Linear ANY-24 and the source-only remediation PR #13. No live ACL, schema, event-trigger, Auth, user, tenant, secret, or deployment changes have been performed.

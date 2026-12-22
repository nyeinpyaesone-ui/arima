# Supabase RLS auto-enable function ACL remediation

## Scope

This change removes direct Data API execution privileges from the platform-owned
`public.rls_auto_enable()` SECURITY DEFINER event-trigger function. It does not
replace the function, change its owner, or disable the `ensure_rls` event trigger.

## Preconditions

Before applying the migration, verify the exact Supabase project ref from the
approved ARIMA environment configuration. Read back:

- `public.rls_auto_enable()` owner, SECURITY DEFINER flag, and ACL;
- the `ensure_rls` event trigger name, enabled state, owner, and function binding;
- current Supabase security advisor findings.

The migration fails closed if the expected function or enabled event-trigger
binding is absent. It revokes EXECUTE from PUBLIC, anon, authenticated, and
service_role. The function owner retains its owner privilege; the event trigger
is not dropped or disabled.

**Migration-history reconciliation — read-only check, 2026-12-22:**
the connected ARIMA project `gjvzghqblfkvdcedyulv` records four repository
migration versions as applied:

- `20261201181859` — `arima_tenant_claim_hook`
- `20261206000100` — `harden_rls_auto_enable_acl`
- `20261210045833` — `revoke_api_access_to_foreign_table`
- `20261222002222` — `revoke_service_role_tenant_hook_execute`

The live catalog confirms the membership table, token-hook function (with
`service_role` EXECUTE revoked), hardened `rls_auto_enable()` ACL, and
enabled `ensure_rls` event-trigger binding. Do not replay any migration or
edit their already-applied SQL files.

The repository's CLI qualification workflow validates the complete migration
chain against a fresh local Supabase database. It has no hosted-project
credentials and cannot mutate the connected project. Any future hosted
migration requires a separate reviewed release workflow, verified target
ref, explicit approval, and pre/post migration readback. Do not use an
unreviewed `supabase db push` as a reconciliation mechanism.
## Qualification

Apply the migration only to an isolated disposable Supabase-compatible database
first, with the reviewed `rls_auto_enable()` function and `ensure_rls` event trigger
present. Then run:

```sh
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 \
  -f supabase/tests/rls_auto_enable_acl.test.sql
```

The test verifies that API roles cannot execute the function, that the
`ensure_rls` event trigger remains enabled and bound, and that creating a
new public table still enables RLS. The test transaction rolls back its table.

After qualification in a fresh disposable environment, rerun the
Supabase security advisor and read back the function ACL and event-trigger
binding. The connected ARIMA project already records the
`20261222002222_revoke_service_role_tenant_hook_execute` migration as
applied and currently has the expected EXECUTE ACL limited to `postgres`
and `supabase_auth_admin` (not `service_role`) with the enabled
event-trigger binding. Do not replay it there. Any future hosted migration
requires an approved target, isolated qualification, a reviewed release
workflow and explicit release approval.

## Rollback

A rollback would re-grant an externally callable SECURITY DEFINER function and
reintroduce the advisor findings. Do not restore broad EXECUTE grants as an
automatic rollback. If the event-trigger behavior fails, preserve the
migration's fail-closed posture and repair the owner-controlled trigger path
under a separately reviewed change.

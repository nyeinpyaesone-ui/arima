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

## Qualification

Apply the migration only to an isolated disposable Supabase-compatible database
first. Then run:

```sh
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 \
  -f supabase/tests/rls_auto_enable_acl.test.sql
```

The test verifies that API roles cannot execute the function, that the
`ensure_rls` event trigger remains enabled and bound, and that creating a
new public table still enables RLS. The test transaction rolls back its table.

After qualification, rerun the Supabase security advisor and read back the
function ACL and event-trigger binding. Do not run this migration against the
connected or production project until the isolated test passes and the exact
target project has been approved.

## Rollback

A rollback would re-grant an externally callable SECURITY DEFINER function and
reintroduce the advisor findings. Do not restore broad EXECUTE grants as an
automatic rollback. If the event-trigger behavior fails, preserve the
migration's fail-closed posture and repair the owner-controlled trigger path
under a separately reviewed change.

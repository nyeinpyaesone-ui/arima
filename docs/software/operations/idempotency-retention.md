# Idempotency retention and pruning

Idempotency records are durable replay evidence for at least the retention window. The policy
minimum and current target is **30 days**; changing it below 30 days requires finance/operations
sign-off and a new forward migration. Never delete rows inside the active replay window.

The retention window used by operator pruning jobs is configured through
`ARIMA_IDEMPOTENCY_RETENTION_DAYS` (default `30`), documented in
`docs/software/operations/environment-variables.md`. The value is passed as
`p_retention` to `public.arima_prune_idempotency_keys`.

Pruning is an operator-only, bounded, tenant-scoped batch operation exposed by migration
`0027_idempotency_retention`:

```sql
-- Run as an authorized operator/database administrator for one tenant at a time.
-- retention must be >= interval '30 days'; batch_limit must be between 1 and 1000.
SELECT public.arima_prune_idempotency_keys('<tenant-uuid>', interval '30 days', 1000);
```

The function:

- requires an explicit tenant ID, sets `app.tenant_id` transaction-locally and filters by that tenant;
- rejects retention shorter than 30 days and batch limits outside `1..1000`;
- only deletes completed (`response_status IS NOT NULL`) records older than the window;
- skips rows locked by concurrent work (`FOR UPDATE SKIP LOCKED`) and returns the deleted count;
- never deletes idempotency records linked to `ai_agent_runs`; AI run history and its replay
  evidence are retained together;
- is `SECURITY DEFINER` with a fixed `search_path`, revoked from `PUBLIC`, and unavailable to the
  runtime API and outbox worker roles.

The runtime role may insert/update replay rows under RLS but has no `DELETE` privilege on
`idempotency_keys`. Schedule pruning outside peak load and run it repeatedly for large tenants;
each call is bounded. There is no automated scheduler in v0.1.0.

Qualification: `scripts/qualification/test-idempotency-retention.sh` (wired into the core
qualification workflow) proves window/bounds/tenant scoping, AI-link retention and role denial.

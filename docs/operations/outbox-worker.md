# PostgreSQL outbox worker

## Delivery contract

Domain handlers insert `integration_outbox` rows in the same PostgreSQL transaction as the business mutation, audit record and idempotency response. The worker is an independent Rust process and reads only through the narrowly granted `arima_outbox_*` database functions. It emits structured aggregate metrics every minute: pending count, dead-letter count, expired-lease count, oldest pending age and cumulative attempts. No event payload or tenant-specific business data is included in those metrics.

Delivery is **at least once**, not exactly once. A destination must deduplicate on the stable `Idempotency-Key` / `X-Arima-Event-Id` value. If the destination accepts an event and the worker crashes before acknowledging it, PostgreSQL will lease and deliver it again. The worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; receivers validate the signature and claims with the configured shared secret.

Redis is not involved in durability, claiming, retry scheduling or acknowledgement.

## Database principal

Provision `arima_outbox_worker` before applying migration `0020_outbox_worker`. It must be a dedicated LOGIN role with:

- `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`
- database CONNECT and schema USAGE only
- EXECUTE on `arima_outbox_tenant_ids()`, `arima_outbox_claim(...)`, `arima_outbox_ack(...)`, `arima_outbox_fail(...)` and `arima_outbox_metrics()`
- no direct SELECT/INSERT/UPDATE/DELETE on business tables or the private tenant registry

The local `scripts/db/bootstrap-roles.sql` provisions this role from `ARIMA_DB_OUTBOX_PASSWORD`. Production/staging provisioning must create the same role through the approved database bootstrap path before migration. Do not grant BYPASSRLS or table-wide access to the worker.

## Runtime configuration

Run `Dockerfile.outbox-worker` as a separate worker process. In the Dev Container Compose environment, the worker is opt-in under the `outbox` profile and starts only after database bootstrap/migrations:

```bash
ARIMA_OUTBOX_WEBHOOK_URL='https://receiver.example/events' \\
ARIMA_OUTBOX_WEBHOOK_SECRET="$ARIMA_OUTBOX_WEBHOOK_SECRET" \\
docker compose --env-file .devcontainer/.env --file .devcontainer/compose.yaml \\
  --profile outbox up -d --build outbox-worker
```

Supply the webhook secret from the shell's secret manager; do not write it to `.devcontainer/.env`. Required environment variables:

- `ARIMA_OUTBOX_DATABASE_URL`: connection string for `arima_outbox_worker` (hosted values must carry `sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt`; see "Hosted database TLS" in `docs/operations/environment-variables.md`)
- `ARIMA_OUTBOX_WEBHOOK_URL`: destination URL; HTTPS is required except loopback development
- `ARIMA_OUTBOX_WEBHOOK_SECRET`: shared HMAC/JWT secret of at least 32 characters

Optional tuning variables:

- `ARIMA_OUTBOX_POLL_INTERVAL_MS` (default 1000; 100–60000)
- `ARIMA_OUTBOX_BATCH_SIZE` (default 20; 1–100)
- `ARIMA_OUTBOX_LEASE_SECONDS` (default 60; 30–900)
- `ARIMA_OUTBOX_MAX_ATTEMPTS` (default 10; 1–20)
- `ARIMA_OUTBOX_BASE_DELAY_SECONDS` (default 2; 1–300)
- `ARIMA_OUTBOX_MAX_DELAY_SECONDS` (default 900; 2–86400)

The lease must exceed the HTTP request timeout (10 seconds) with operational margin. The worker delivers at most eight events concurrently; the default 60-second lease provides margin over the 10-second HTTP timeout and bounded database acknowledgement wait. Keep webhook credentials in the deployment secret manager; never commit them or put them in the Dev Container environment file.

## Retry and recovery

- Claims are tenant-scoped, atomic and use `FOR UPDATE SKIP LOCKED`.
- Each claim increments attempts and receives a fresh fencing token plus an expiring lease.
- Acknowledgement/failure is accepted only for the current, unexpired lease token.
- Retry delay is exponential and capped. Exhausted events receive `dead_lettered_at` and retain a bounded `last_error`.
- Expired leases can be reclaimed after worker crashes. A stale worker cannot acknowledge a newer lease.
- Dead-letter requeue is an operator-controlled action. Before requeueing, inspect the destination failure, confirm the downstream idempotency behavior, record the operator/reason in the incident or audit record, then reset only the selected event for its tenant.

Dead-letter visibility (run as an authorized operator; replace the tenant ID):

```sql
BEGIN;
SELECT set_config('app.tenant_id', '<tenant-uuid>', true);
SELECT id, event_type, aggregate_type, aggregate_id, attempts,
       last_error, occurred_at, dead_lettered_at
FROM integration_outbox
WHERE tenant_id = '<tenant-uuid>' AND dead_lettered_at IS NOT NULL
ORDER BY dead_lettered_at;
COMMIT;
```

Use the tested operator script for requeueing (run it from an approved operator session with an operator-only database connection; never with `RUST_DATABASE_URL` or `ARIMA_OUTBOX_DATABASE_URL`):

```bash
ARIMA_DB_OPERATOR_URL="postgresql://<operator>@<host>/<db>" \
  bash scripts/operations/requeue-outbox-dead-letter.sh \
    '<tenant-uuid>' '<event-uuid>' '<actor-user-uuid>' '<operator reason>'
```

The script requires three explicit UUIDs and a non-empty single-line reason (at most 500 characters), sets `app.tenant_id` transaction-locally, resets only one unpublished dead-lettered row for that tenant, writes an immutable `audit_events` record (`integration_outbox.requeued`) in the same transaction, and aborts unless exactly one row was updated. It refuses cross-tenant ID confusion and repeated requeue. The runtime API role has no `UPDATE`/`DELETE` privilege on `integration_outbox` and cannot execute this action; the worker role has no direct table access. The legacy `integrations.outbox.reconcile` permission from migration `0020` remains unused by any API route; removing it requires a separate approved forward migration.

Equivalent manual operator SQL for review/audit (replace all IDs and the reason; the transaction writes an immutable audit event and aborts unless exactly one dead-letter is requeued):

```sql
BEGIN;
SELECT set_config('app.tenant_id', '<tenant-uuid>', true);
DO $
DECLARE
    v_tenant_id uuid := '<tenant-uuid>';
    v_event_id uuid := '<event-uuid>';
    v_actor_id uuid := '<actor-user-uuid>';
    v_rows integer;
BEGIN
    UPDATE public.integration_outbox
    SET dead_lettered_at = NULL,
        attempts = 0,
        available_at = now(),
        lease_token = NULL,
        lease_expires_at = NULL,
        last_error = NULL
    WHERE tenant_id = v_tenant_id
      AND id = v_event_id
      AND published_at IS NULL
      AND dead_lettered_at IS NOT NULL;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    IF v_rows <> 1 THEN
        RAISE EXCEPTION 'expected exactly one dead-lettered event, updated %', v_rows;
    END IF;

    INSERT INTO public.audit_events
        (id, tenant_id, actor_user_id, action, entity_type, entity_id, event_data)
    VALUES
        (gen_random_uuid(), v_tenant_id, v_actor_id,
         'integration_outbox.requeued', 'integration_outbox', v_event_id::text,
         jsonb_build_object('reason', '<operator-reason>'));
END;
$;
COMMIT;
```

Do not bulk-reset dead letters. The runtime API role must not expose this operator action.

## Qualification

`scripts/qualification/test-outbox-worker.sh` exercises tenant registry visibility, lease expiry/reclaim, stale-token fencing, bounded retry, dead-lettering, acknowledgement, concurrent claims and denial of direct table access against disposable PostgreSQL. `scripts/qualification/test-outbox-dead-letter-requeue.sh` qualifies the operator script's single-row tenant-scoped requeue, same-transaction audit evidence, duplicate/cross-tenant rejection and runtime/worker role denial. Rust tests verify the signed delivery token. These tests do not prove a live destination is available or production delivery SLOs; those require isolated staging with a real receiver and explicit cutover approval.

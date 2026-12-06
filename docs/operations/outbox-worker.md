# PostgreSQL outbox worker

## Delivery contract

Domain handlers insert `integration_outbox` rows in the same PostgreSQL transaction as the business mutation, audit record and idempotency response. The worker is an independent Rust process and reads only through the narrowly granted `arima_outbox_*` database functions.

Delivery is **at least once**, not exactly once. A destination must deduplicate on the stable `Idempotency-Key` / `X-Arima-Event-Id` value. If the destination accepts an event and the worker crashes before acknowledging it, PostgreSQL will lease and deliver it again. The worker signs a short-lived HS256 JWT in `X-Arima-Delivery-Token`; receivers validate the signature and claims with the configured shared secret.

Redis is not involved in durability, claiming, retry scheduling or acknowledgement.

## Database principal

Provision `arima_outbox_worker` before applying migration `0020_outbox_worker`. It must be a dedicated LOGIN role with:

- `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`
- database CONNECT and schema USAGE only
- EXECUTE on `arima_outbox_tenant_ids()`, `arima_outbox_claim(...)`, `arima_outbox_ack(...)` and `arima_outbox_fail(...)`
- no direct SELECT/INSERT/UPDATE/DELETE on business tables or the private tenant registry

The local `scripts/db/bootstrap-roles.sql` provisions this role from `ARIMA_DB_OUTBOX_PASSWORD`. Production/staging provisioning must create the same role through the approved database bootstrap path before migration. Do not grant BYPASSRLS or table-wide access to the worker.

## Runtime configuration

Run `Dockerfile.outbox-worker` as a separate worker process. Required environment variables:

- `ARIMA_OUTBOX_DATABASE_URL`: connection string for `arima_outbox_worker`
- `ARIMA_OUTBOX_WEBHOOK_URL`: destination URL; HTTPS is required except loopback development
- `ARIMA_OUTBOX_WEBHOOK_SECRET`: shared HMAC/JWT secret of at least 32 characters

Optional tuning variables:

- `ARIMA_OUTBOX_POLL_INTERVAL_MS` (default 1000; 100–60000)
- `ARIMA_OUTBOX_BATCH_SIZE` (default 20; 1–100)
- `ARIMA_OUTBOX_LEASE_SECONDS` (default 60; 15–900)
- `ARIMA_OUTBOX_MAX_ATTEMPTS` (default 10; 1–20)
- `ARIMA_OUTBOX_BASE_DELAY_SECONDS` (default 2; 1–300)
- `ARIMA_OUTBOX_MAX_DELAY_SECONDS` (default 900; 2–86400)

The lease must exceed the HTTP request timeout (10 seconds) with operational margin. Keep webhook credentials in the deployment secret manager; never commit them or put them in the Dev Container environment file.

## Retry and recovery

- Claims are tenant-scoped, atomic and use `FOR UPDATE SKIP LOCKED`.
- Each claim increments attempts and receives a fresh fencing token plus an expiring lease.
- Acknowledgement/failure is accepted only for the current, unexpired lease token.
- Retry delay is exponential and capped. Exhausted events receive `dead_lettered_at` and retain a bounded `last_error`.
- Expired leases can be reclaimed after worker crashes. A stale worker cannot acknowledge a newer lease.
- Dead-letter requeue is an operator-controlled action. Before requeueing, inspect the destination failure, confirm the downstream idempotency behavior, record the operator/reason in the incident or audit record, then reset only the selected event for its tenant.

Example operator requeue (run as an authorized database operator after recording the incident; replace all IDs and verify the row count):

```sql
BEGIN;
SELECT set_config('app.tenant_id', '<tenant-uuid>', true);
UPDATE integration_outbox
SET dead_lettered_at = NULL,
    attempts = 0,
    available_at = now(),
    lease_token = NULL,
    lease_expires_at = NULL,
    last_error = NULL
WHERE tenant_id = '<tenant-uuid>'
  AND id = '<event-uuid>'
  AND published_at IS NULL
  AND dead_lettered_at IS NOT NULL;
-- Require exactly one affected row; otherwise ROLLBACK.
COMMIT;
```

Do not bulk-reset dead letters. The runtime API role must not expose this operator action.

## Qualification

`scripts/qualification/test-outbox-worker.sh` exercises tenant registry visibility, lease expiry/reclaim, stale-token fencing, bounded retry, dead-lettering, acknowledgement, concurrent claims and denial of direct table access against disposable PostgreSQL. Rust tests verify the signed delivery token. These tests do not prove a live destination is available or production delivery SLOs; those require isolated staging with a real receiver and explicit cutover approval.

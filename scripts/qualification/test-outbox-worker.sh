#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${ARIMA_OUTBOX_DATABASE_URL:?ARIMA_OUTBOX_DATABASE_URL is required}"
command -v psql >/dev/null
command -v python3 >/dev/null

tenant_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"
lease_event_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"
retry_event_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"
concurrent_event_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"

require_uuid() {
  [[ "$1" =~ ^[[:xdigit:]]{8}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{12}$ ]] || {
    echo "Outbox qualification received an invalid UUID value." >&2
    exit 1
  }
}
for value in "$tenant_id" "$lease_event_id" "$retry_event_id" "$concurrent_event_id"; do
  require_uuid "$value"
done

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" \
  --set lease_event_id="$lease_event_id" \
  --set retry_event_id="$retry_event_id" \
  --set concurrent_event_id="$concurrent_event_id" <<'SQL'
INSERT INTO tenants (id, name, slug)
VALUES (:'tenant_id'::uuid, 'Outbox worker qualification', 'outbox-' || replace(:'tenant_id', '-', ''));

INSERT INTO integration_outbox
    (id, tenant_id, event_type, aggregate_type, aggregate_id, payload, occurred_at)
VALUES
    (:'lease_event_id'::uuid, :'tenant_id'::uuid, 'qualification.lease', 'qualification', :'lease_event_id'::uuid, '{"case":"lease-expiry"}', now() - interval '3 seconds'),
    (:'retry_event_id'::uuid, :'tenant_id'::uuid, 'qualification.retry', 'qualification', :'retry_event_id'::uuid, '{"case":"retry-and-ack"}', now() - interval '2 seconds'),
    (:'concurrent_event_id'::uuid, :'tenant_id'::uuid, 'qualification.concurrent', 'qualification', :'concurrent_event_id'::uuid, '{"case":"multi-worker-claim"}', now() - interval '1 second');
SQL

# The worker can enumerate opaque tenant IDs and invoke only the guarded functions.
tenant_seen="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" \
  --command "SELECT count(*) FROM public.arima_outbox_tenant_ids() WHERE tenant_id = '${tenant_id}'::uuid")"
[[ "$tenant_seen" == "1" ]]

initial_metrics="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --command "SELECT pending_count::text || '|' || dead_letter_count::text FROM public.arima_outbox_metrics()")"
[[ "$initial_metrics" == "3|0" ]]

claim_event() {
  psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
    --set tenant_id="$tenant_id" \
    --command "BEGIN; SELECT id::text || '|' || lease_token::text || '|' || attempts::text FROM public.arima_outbox_claim('${tenant_id}'::uuid, 1, 15, 3); COMMIT;"
}

# Simulate a worker crash after claim: expiry allows a second worker to reclaim
# the event with a new fencing token and incremented attempt count.
first_claim="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" \
  --command "BEGIN; SELECT id::text || '|' || lease_token::text || '|' || attempts::text FROM public.arima_outbox_claim('${tenant_id}'::uuid, 1, 15, 2); COMMIT;" | grep "$lease_event_id")"
IFS='|' read -r first_id first_token first_attempt <<< "$first_claim"
require_uuid "$first_token"
[[ "$first_id" == "$lease_event_id" && "$first_attempt" == "1" ]]

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 --set event_id="$lease_event_id" \
  --command "UPDATE integration_outbox SET lease_expires_at = now() - interval '1 second' WHERE id = '${lease_event_id}'::uuid" >/dev/null

second_claim="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" \
  --command "BEGIN; SELECT id::text || '|' || lease_token::text || '|' || attempts::text FROM public.arima_outbox_claim('${tenant_id}'::uuid, 1, 15, 2); COMMIT;" | grep "$lease_event_id")"
IFS='|' read -r second_id second_token second_attempt <<< "$second_claim"
require_uuid "$second_token"
[[ "$second_id" == "$lease_event_id" && "$second_attempt" == "2" && "$first_token" != "$second_token" ]]

stale_ack="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set event_id="$lease_event_id" --set token="$first_token" \
  --command "BEGIN; SELECT public.arima_outbox_ack('${tenant_id}'::uuid, '${lease_event_id}'::uuid, '${first_token}'::uuid); COMMIT;")"
[[ "$stale_ack" == "f" ]]

dead_lettered="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set event_id="$lease_event_id" --set token="$second_token" \
  --command "BEGIN; SELECT public.arima_outbox_fail('${tenant_id}'::uuid, '${lease_event_id}'::uuid, '${second_token}'::uuid, 'simulated poison event', 2, 1, 1); COMMIT;")"
[[ "$dead_lettered" == "t" ]]

dead_letter_count="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set event_id="$lease_event_id" \
  --command "SELECT count(*) FROM integration_outbox WHERE id = '${lease_event_id}'::uuid AND dead_lettered_at IS NOT NULL")"
[[ "$dead_letter_count" == "1" ]]

# Transient failure schedules a bounded retry; the same event is then acked.
retry_claim="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" \
  --command "BEGIN; SELECT id::text || '|' || lease_token::text || '|' || attempts::text FROM public.arima_outbox_claim('${tenant_id}'::uuid, 1, 15, 3); COMMIT;" | grep "$retry_event_id")"
IFS='|' read -r retry_id retry_token retry_attempt <<< "$retry_claim"
require_uuid "$retry_token"
[[ "$retry_id" == "$retry_event_id" && "$retry_attempt" == "1" ]]

retry_scheduled="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set event_id="$retry_event_id" --set token="$retry_token" \
  --command "BEGIN; SELECT public.arima_outbox_fail('${tenant_id}'::uuid, '${retry_event_id}'::uuid, '${retry_token}'::uuid, 'simulated transient failure', 3, 1, 1); COMMIT;")"
[[ "$retry_scheduled" == "t" ]]

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 --set event_id="$retry_event_id" \
  --command "UPDATE integration_outbox SET available_at = now() - interval '1 minute' WHERE id = '${retry_event_id}'::uuid" >/dev/null

retry_claimed="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" \
  --command "BEGIN; SELECT id::text || '|' || lease_token::text || '|' || attempts::text FROM public.arima_outbox_claim('${tenant_id}'::uuid, 1, 15, 3); COMMIT;" | grep "$retry_event_id")"
IFS='|' read -r retry_id retry_token retry_attempt <<< "$retry_claimed"
require_uuid "$retry_token"
[[ "$retry_id" == "$retry_event_id" && "$retry_attempt" == "2" ]]

acked="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set event_id="$retry_event_id" --set token="$retry_token" \
  --command "BEGIN; SELECT public.arima_outbox_ack('${tenant_id}'::uuid, '${retry_event_id}'::uuid, '${retry_token}'::uuid); COMMIT;")"
[[ "$acked" == "t" ]]

published_count="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set event_id="$retry_event_id" \
  --command "SELECT count(*) FROM integration_outbox WHERE id = '${retry_event_id}'::uuid AND published_at IS NOT NULL AND lease_token IS NULL")"
[[ "$published_count" == "1" ]]

# Concurrent workers may each claim different events, but never the same event.
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT
claim_event >"$tmp_dir/worker-a" &
pid_a=$!
claim_event >"$tmp_dir/worker-b" &
pid_b=$!
wait "$pid_a"
wait "$pid_b"
claimed="$(cat "$tmp_dir/worker-a" "$tmp_dir/worker-b" | grep -c "$concurrent_event_id" || true)"
[[ "$claimed" == "1" ]]

# The worker role has no direct access to the event or tenant-registry tables.
if psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --command 'SELECT count(*) FROM integration_outbox' >/dev/null 2>&1; then
  echo "Outbox worker unexpectedly has direct table access." >&2
  exit 1
fi

# Leave the database clean so the exact qualification chain is repeatable.
psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --set ON_ERROR_STOP=1 \
  --command "DELETE FROM integration_outbox WHERE tenant_id = '${tenant_id}'::uuid; DELETE FROM integration_outbox_tenants WHERE tenant_id = '${tenant_id}'::uuid; DELETE FROM tenants WHERE id = '${tenant_id}'::uuid;" >/dev/null

echo "Outbox worker qualification passed: tenant isolation, lease expiry/fencing, bounded retry, dead-lettering, acknowledgement and concurrent claims."

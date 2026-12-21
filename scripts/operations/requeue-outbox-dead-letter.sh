#!/usr/bin/env bash
# Operator-only, audited single-row outbox dead-letter requeue.
# Usage: ARIMA_DB_OPERATOR_URL=... requeue-outbox-dead-letter.sh <tenant-uuid> <event-uuid> <actor-user-uuid> <reason>
set -Eeuo pipefail

if [[ $# -ne 4 ]]; then
  echo "Usage: $0 <tenant-uuid> <event-uuid> <actor-user-uuid> <reason>" >&2
  exit 64
fi

: "${ARIMA_DB_OPERATOR_URL:?ARIMA_DB_OPERATOR_URL must be an authorized operator database connection}"
command -v psql >/dev/null

tenant_id="$1"
event_id="$2"
actor_id="$3"
reason="$4"

require_uuid() {
  [[ "$1" =~ ^[[:xdigit:]]{8}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{4}-[[:xdigit:]]{12}$ ]] || {
    echo "Invalid UUID argument: $1" >&2
    exit 64
  }
}
require_uuid "$tenant_id"
require_uuid "$event_id"
require_uuid "$actor_id"

if [[ -z "${reason//[[:space:]]/}" ]]; then
  echo "A non-empty operator reason is required." >&2
  exit 64
fi
if [[ ${#reason} -gt 500 ]]; then
  echo "Operator reason must be at most 500 characters." >&2
  exit 64
fi
if [[ "$reason" == *$'\n'* || "$reason" == *$'\r'* ]]; then
  echo "Operator reason must be a single line." >&2
  exit 64
fi

psql "$ARIMA_DB_OPERATOR_URL" --set ON_ERROR_STOP=1 --no-psqlrc --quiet \
  --set tenant_id="$tenant_id" \
  --set event_id="$event_id" \
  --set actor_id="$actor_id" \
  --set reason="$reason" <<'SQL'
BEGIN;
SELECT set_config('app.tenant_id', :'tenant_id', true);
SELECT set_config('arima.requeue_event_id', :'event_id', true);
SELECT set_config('arima.requeue_actor_id', :'actor_id', true);
SELECT set_config('arima.requeue_reason', :'reason', true);
DO $$
DECLARE
    v_tenant_id uuid := current_setting('app.tenant_id')::uuid;
    v_event_id uuid := current_setting('arima.requeue_event_id')::uuid;
    v_actor_id uuid := current_setting('arima.requeue_actor_id')::uuid;
    v_reason text := current_setting('arima.requeue_reason');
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
        (id, tenant_id, actor_user_id, action, entity_type, entity_id, request_id, event_data)
    VALUES
        (gen_random_uuid(), v_tenant_id, v_actor_id,
         'integration_outbox.requeued', 'integration_outbox', v_event_id::text,
         'operator-requeue:' || v_event_id::text,
         json_build_object('reason', v_reason, 'source', 'operator_script'));
END;
$$;
COMMIT;
SQL

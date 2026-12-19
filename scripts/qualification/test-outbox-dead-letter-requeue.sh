#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${RUST_DATABASE_URL:?RUST_DATABASE_URL is required}"
: "${ARIMA_OUTBOX_DATABASE_URL:?ARIMA_OUTBOX_DATABASE_URL is required}"
command -v psql >/dev/null
command -v python3 >/dev/null

script="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)/operations/requeue-outbox-dead-letter.sh"

tenant_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
tenant_b="$(python3 -c 'import uuid; print(uuid.uuid4())')"
actor_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
event_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
event_b="$(python3 -c 'import uuid; print(uuid.uuid4())')"

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" --set tenant_b="$tenant_b" --set actor_a="$actor_a" \
  --set event_a="$event_a" --set event_b="$event_b" <<'SQL'
INSERT INTO tenants (id, name, slug) VALUES
    (:'tenant_a'::uuid, 'Requeue A', 'requeue-a-' || replace(:'tenant_a', '-', '')),
    (:'tenant_b'::uuid, 'Requeue B', 'requeue-b-' || replace(:'tenant_b', '-', ''));
INSERT INTO users (id, tenant_id, email, password_hash, display_name)
VALUES (:'actor_a'::uuid, :'tenant_a'::uuid, 'operator@example.invalid', 'not-a-secret', 'Operator');
INSERT INTO integration_outbox
    (id, tenant_id, event_type, aggregate_type, aggregate_id, payload, attempts, last_error, dead_lettered_at)
VALUES
    (:'event_a'::uuid, :'tenant_a'::uuid, 'qualification.requeue', 'qualification', :'event_a'::uuid, '{"case":"requeue"}', 3, 'simulated poison', now()),
    (:'event_b'::uuid, :'tenant_b'::uuid, 'qualification.requeue', 'qualification', :'event_b'::uuid, '{"case":"cross-tenant"}', 3, 'simulated poison', now());
SQL

# Successful single-row requeue resets only that event and writes one audit row in the same tx.
ARIMA_DB_OPERATOR_URL="$ARIMA_DB_ADMIN_URL" \
  bash "$script" "$tenant_a" "$event_a" "$actor_a" "downstream retry approved" >/dev/null

state="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" --set event_a="$event_a" <<'SQL'
SELECT attempts::text || '|' || (dead_lettered_at IS NULL)::text || '|' || (lease_token IS NULL)::text || '|' ||
       (published_at IS NULL)::text || '|' ||
       (SELECT count(*)::text FROM audit_events
         WHERE tenant_id = :'tenant_a'::uuid
           AND action = 'integration_outbox.requeued'
           AND entity_type = 'integration_outbox'
           AND entity_id = :'event_a'
           AND event_data->>'reason' = 'downstream retry approved')
FROM integration_outbox WHERE id = :'event_a'::uuid;
SQL
)"
[[ "$state" == "0|true|true|true|1" ]]

# Repeating the requeue fails (no dead-letter left) and does not add an audit row.
if ARIMA_DB_OPERATOR_URL="$ARIMA_DB_ADMIN_URL" \
  bash "$script" "$tenant_a" "$event_a" "$actor_a" "duplicate attempt" >/dev/null 2>&1; then
  echo "requeueing an already-requeued event succeeded" >&2
  exit 1
fi
audit_count="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" --set event_a="$event_a" <<'SQL'
SELECT count(*) FROM audit_events
 WHERE tenant_id = :'tenant_a'::uuid
   AND action = 'integration_outbox.requeued'
   AND entity_id = :'event_a';
SQL
)"
[[ "$audit_count" == "1" ]]

# Cross-tenant ID confusion fails closed and leaves tenant B's dead letter intact.
if ARIMA_DB_OPERATOR_URL="$ARIMA_DB_ADMIN_URL" \
  bash "$script" "$tenant_a" "$event_b" "$actor_a" "wrong tenant" >/dev/null 2>&1; then
  echo "cross-tenant requeue succeeded" >&2
  exit 1
fi
still_dead="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set event_b="$event_b" <<'SQL'
SELECT (dead_lettered_at IS NOT NULL)::text || '|' || attempts::text
  FROM integration_outbox WHERE id = :'event_b'::uuid;
SQL
)"
[[ "$still_dead" == "true|3" ]]

# Runtime and worker roles must not be able to requeue or directly update outbox rows.
if ARIMA_DB_OPERATOR_URL="$RUST_DATABASE_URL" \
  bash "$script" "$tenant_a" "$event_b" "$actor_a" "runtime attempt" >/dev/null 2>&1; then
  echo "runtime role executed operator requeue" >&2
  exit 1
fi
if ARIMA_DB_OPERATOR_URL="$ARIMA_OUTBOX_DATABASE_URL" \
  bash "$script" "$tenant_a" "$event_b" "$actor_a" "worker attempt" >/dev/null 2>&1; then
  echo "worker role executed operator requeue" >&2
  exit 1
fi
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_b="$tenant_b" --set event_b="$event_b" <<'SQL' >/dev/null 2>&1
BEGIN;
SELECT set_config('app.tenant_id', :'tenant_b', true);
UPDATE integration_outbox SET dead_lettered_at = NULL WHERE id = :'event_b'::uuid;
COMMIT;
SQL
then
  echo "runtime role updated integration_outbox directly" >&2
  exit 1
fi
echo "Outbox dead-letter requeue qualification passed."

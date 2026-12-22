#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${ARIMA_OUTBOX_DATABASE_URL:?ARIMA_OUTBOX_DATABASE_URL is required}"
: "${RUST_DATABASE_URL:?RUST_DATABASE_URL is required}"
command -v psql >/dev/null
command -v python3 >/dev/null

tenant_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"
dead_1="$(python3 -c 'import uuid; print(uuid.uuid4())')"
dead_2="$(python3 -c 'import uuid; print(uuid.uuid4())')"
dead_3="$(python3 -c 'import uuid; print(uuid.uuid4())')"
dead_4="$(python3 -c 'import uuid; print(uuid.uuid4())')"
dead_5="$(python3 -c 'import uuid; print(uuid.uuid4())')"
replay_token_1="$(python3 -c 'import uuid; print(uuid.uuid4())')"
replay_token_2="$(python3 -c 'import uuid; print(uuid.uuid4())')"
replay_token_batch="$(python3 -c 'import uuid; print(uuid.uuid4())')"

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" \
  --set dead_1="$dead_1" --set dead_2="$dead_2" --set dead_3="$dead_3" \
  --set dead_4="$dead_4" --set dead_5="$dead_5" <<'SQL'
INSERT INTO tenants (id, name, slug)
VALUES (:'tenant_id'::uuid, 'Outbox Replay Qualification', 'outbox-replay-' || replace(:'tenant_id', '-', ''));

INSERT INTO integration_outbox
    (id, tenant_id, event_type, aggregate_type, aggregate_id, payload, occurred_at, attempts, dead_lettered_at, last_error)
VALUES
    (:'dead_1'::uuid, :'tenant_id'::uuid, 'replay.test', 'replay', :'dead_1'::uuid, '{"case":"dead-1"}', now() - interval '2 hours', 5, now() - interval '1 hour', 'max attempts exceeded'),
    (:'dead_2'::uuid, :'tenant_id'::uuid, 'replay.test', 'replay', :'dead_2'::uuid, '{"case":"dead-2"}', now() - interval '3 hours', 5, now() - interval '2 hours', 'webhook timeout'),
    (:'dead_3'::uuid, :'tenant_id'::uuid, 'replay.test', 'replay', :'dead_3'::uuid, '{"case":"dead-3"}', now() - interval '4 hours', 5, now() - interval '3 hours', 'permanent failure'),
    (:'dead_4'::uuid, :'tenant_id'::uuid, 'replay.test', 'replay', :'dead_4'::uuid, '{"case":"dead-4"}', now() - interval '5 hours', 5, now() - interval '4 hours', 'max attempts exceeded'),
    (:'dead_5'::uuid, :'tenant_id'::uuid, 'replay.test', 'replay', :'dead_5'::uuid, '{"case":"dead-5"}', now() - interval '6 hours', 5, now() - interval '5 hours', 'webhook 500');
SQL

# --- Test 1: Dry-run reports eligible events ---
dry_run_count="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM public.arima_outbox_dead_letter_dry_run(:'tenant_id'::uuid, 10, true);
SQL
)"
[[ "$dry_run_count" == "5" ]] || { echo "dry-run returned $dry_run_count, expected 5" >&2; exit 1; }

# Verify dry-run doesn't mutate state
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM integration_outbox WHERE tenant_id = :'tenant_id'::uuid AND dead_lettered_at IS NOT NULL;
SQL
)"
[[ "$remaining" == "5" ]] || { echo "dry-run mutated state, remaining: $remaining" >&2; exit 1; }

# --- Test 2: Single replay with dry-run (check eligibility) ---
replay_token_1_val="$replay_token_1"
dry_replay="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL'
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, :'replay_token_1'::uuid, 'dry-run test', true);
SQL
)"
[[ "$dry_replay" == "t" ]] || { echo "single dry-run replay returned $dry_replay, expected t" >&2; exit 1; }

# Verify no state change
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" <<'SQL'
SELECT count(*) FROM integration_outbox WHERE id = :'dead_1'::uuid AND dead_lettered_at IS NOT NULL;
SQL
)"
[[ "$remaining" == "1" ]] || { echo "dry-run single replay mutated state" >&2; exit 1; }

# --- Test 3: Actual single replay ---
actual_replay="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL'
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, :'replay_token_1'::uuid, 'operator manual replay', false);
SQL
)"
[[ "$actual_replay" == "t" ]] || { echo "actual single replay returned $actual_replay, expected t" >&2; exit 1; }

# Verify event is no longer dead-lettered and is available for redelivery
replayed="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" <<'SQL'
SELECT
    (dead_lettered_at IS NULL)::text || '|' ||
    (last_error IS NULL)::text || '|' ||
    (attempts = 0)::text || '|' ||
    (available_at IS NOT NULL AND available_at <= now())::text
FROM integration_outbox WHERE id = :'dead_1'::uuid;
SQL
)"
[[ "$replayed" == "t|t|t|t" ]] || { echo "single replay didn't reset event correctly: $replayed" >&2; exit 1; }

# --- Test 4: Batch dry-run ---
batch_dry_count="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 10, :'replay_token_batch'::uuid, 'batch dry-run', true);
SQL
)"
# 4 remaining (dead_1 was replayed)
[[ "$batch_dry_count" == "4" ]] || { echo "batch dry-run returned $batch_dry_count, expected 4" >&2; exit 1; }

# --- Test 5: Actual batch replay (limit 2) ---
batch_replay_count="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set replay_token_batch="$replay_token_batch" <<'SQL'
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 2, :'replay_token_batch'::uuid, 'batch replay test', false);
SQL
)"
[[ "$batch_replay_count" == "2" ]] || { echo "batch replay returned $batch_replay_count, expected 2" >&2; exit 1; }

# Verify exactly 2 events replayed
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM integration_outbox WHERE tenant_id = :'tenant_id'::uuid AND dead_lettered_at IS NOT NULL;
SQL
)"
[[ "$remaining" == "2" ]] || { echo "batch replay: expected 2 remaining dead-lettered, got $remaining" >&2; exit 1; }

# --- Test 6: Audit log populated ---
audit_count="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM public.outbox_replay_audit WHERE tenant_id = :'tenant_id'::uuid;
SQL
)"
# dry-run single (1) + actual single (1) + batch dry-run (1) + batch actual (1) = 4
[[ "$audit_count" == "4" ]] || { echo "audit log has $audit_count entries, expected 4" >&2; exit 1; }

# Verify audit entries have correct dry_run flags
dry_run_audit="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT dry_run, action, rows_affected FROM public.outbox_replay_audit
WHERE tenant_id = :'tenant_id'::uuid
ORDER BY invoked_at;
SQL
)"
echo "$dry_run_audit" | grep -q '^t|replay|0$' || { echo "first audit entry not dry-run replay: $dry_run_audit" >&2; exit 1; }
echo "$dry_run_audit" | grep -q '^f|replay|1$' || { echo "second audit entry not actual replay: $dry_run_audit" >&2; exit 1; }
echo "$dry_run_audit" | grep -q '^t|replay|0$' || { echo "third audit entry not dry-run batch: $dry_run_audit" >&2; exit 1; }
echo "$dry_run_audit" | grep -q '^f|replay|2$' || { echo "fourth audit entry not actual batch: $dry_run_audit" >&2; exit 1; }

# --- Test 7: Idempotent replay (same replay_token should not replay again) ---
# Try to replay the same event with same token - should return false (already replayed)
# Note: event dead_1 is no longer dead-lettered, so replay should return false
replay_again="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL'
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, :'replay_token_1'::uuid, 'duplicate replay attempt', false);
SQL
)"
[[ "$replay_again" == "f" ]] || { echo "idempotent replay returned $replay_again, expected f" >&2; exit 1; }

# --- Test 8: Replay non-existent event returns false ---
non_existent="$(python3 -c 'import uuid; print(uuid.uuid4())')"
replay_none="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set non_existent="$non_existent" --set replay_token_1="$replay_token_1" <<'SQL'
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'non_existent'::uuid, :'replay_token_1'::uuid, 'non-existent event', false);
SQL
)"
[[ "$replay_none" == "f" ]] || { echo "replay non-existent returned $replay_none, expected f" >&2; exit 1; }

# --- Test 9: Batch limit respected ---
# Add 3 more dead events
extra_1="$(python3 -c 'import uuid; print(uuid.uuid4())')"
extra_2="$(python3 -c 'import uuid; print(uuid.uuid4())')"
extra_3="$(python3 -c 'import uuid; print(uuid.uuid4())')"
batch_token_3="$(python3 -c 'import uuid; print(uuid.uuid4())')"

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set extra_1="$extra_1" --set extra_2="$extra_2" --set extra_3="$extra_3" <<'SQL'
INSERT INTO integration_outbox
    (id, tenant_id, event_type, aggregate_type, aggregate_id, payload, occurred_at, attempts, dead_lettered_at, last_error)
VALUES
    (:'extra_1'::uuid, :'tenant_id'::uuid, 'replay.batch', 'replay', :'extra_1'::uuid, '{"case":"extra-1"}', now() - interval '2 hours', 5, now() - interval '1 hour', 'max attempts'),
    (:'extra_2'::uuid, :'tenant_id'::uuid, 'replay.batch', 'replay', :'extra_2'::uuid, '{"case":"extra-2"}', now() - interval '2 hours', 5, now() - interval '1 hour', 'max attempts'),
    (:'extra_3'::uuid, :'tenant_id'::uuid, 'replay.batch', 'replay', :'extra_3'::uuid, '{"case":"extra-3"}', now() - interval '2 hours', 5, now() - interval '1 hour', 'max attempts');
SQL

# Batch replay with limit 2
batch_limit_2="$(psql "$ARIMA_OUTBOX_DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" --set batch_token_3="$batch_token_3" <<'SQL'
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 2, :'batch_token_3'::uuid, 'batch limit test', false);
SQL
)"
[[ "$batch_limit_2" == "2" ]] || { echo "batch limit 2 returned $batch_limit_2, expected 2" >&2; exit 1; }

# Verify 1 remains
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM integration_outbox WHERE tenant_id = :'tenant_id'::uuid AND dead_lettered_at IS NOT NULL;
SQL
)"
[[ "$remaining" == "1" ]] || { echo "after batch limit 2, expected 1 remaining, got $remaining" >&2; exit 1; }

# --- Test 10: Validation guards ---
# Missing tenant_id
if psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_replay(NULL, :'dead_1'::uuid, :'replay_token_1'::uuid, 'test', false);
SQL
then
  echo "missing tenant_id was accepted" >&2
  exit 1
fi

# Missing replay_token
if psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, NULL, 'test', false);
SQL
then
  echo "missing replay_token was accepted" >&2
  exit 1
fi

# Empty reason
if psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, :'replay_token_1'::uuid, '', false);
SQL
then
  echo "empty reason was accepted" >&2
  exit 1
fi

# Batch limit bounds
if psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set batch_token_3="$batch_token_3" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 0, :'batch_token_3'::uuid, 'test', false);
SQL
then
  echo "batch limit 0 was accepted" >&2
  exit 1
fi
if psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set batch_token_3="$batch_token_3" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 101, :'batch_token_3'::uuid, 'test', false);
SQL
then
  echo "batch limit 101 was accepted" >&2
  exit 1
fi

# --- Test 11: Error audit logging ---
error_audit_before="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM public.outbox_replay_audit WHERE tenant_id = :'tenant_id'::uuid AND error_message IS NOT NULL;
SQL
)"
# Trigger an error (missing event_id)
psql "$ARIMA_OUTBOX_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set replay_token_1="$replay_token_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, NULL, :'replay_token_1'::uuid, 'test', false);
SQL
error_audit_after="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_id="$tenant_id" <<'SQL'
SELECT count(*) FROM public.outbox_replay_audit WHERE tenant_id = :'tenant_id'::uuid AND error_message IS NOT NULL;
SQL
)"
[[ "$error_audit_after" -gt "$error_audit_before" ]] || { echo "error not logged to audit table" >&2; exit 1; }

# --- Test 12: Runtime role must not execute replay functions ---
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set dead_1="$dead_1" --set replay_token_1="$replay_token_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_replay(:'tenant_id'::uuid, :'dead_1'::uuid, :'replay_token_1'::uuid, 'test', false);
SQL
then
  echo "runtime role executed the replay function" >&2
  exit 1
fi

if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" --set replay_token_1="$replay_token_1" <<'SQL' >/dev/null 2>&1
SELECT public.arima_outbox_dead_letter_batch_replay(:'tenant_id'::uuid, 10, :'replay_token_1'::uuid, 'test', false);
SQL
then
  echo "runtime role executed the batch replay function" >&2
  exit 1
fi

if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_id="$tenant_id" <<'SQL' >/dev/null 2>&1
SELECT count(*) FROM public.outbox_replay_audit WHERE tenant_id = :'tenant_id'::uuid;
SQL
then
  echo "runtime role read the replay audit table" >&2
  exit 1
fi

echo "Outbox dead-letter replay qualification passed (dry-run, single/batch replay, audit, idempotency, validation)."
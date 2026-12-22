#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${RUST_DATABASE_URL:?RUST_DATABASE_URL is required}"
command -v psql >/dev/null
command -v python3 >/dev/null

tenant_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
tenant_b="$(python3 -c 'import uuid; print(uuid.uuid4())')"
user_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
old_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
boundary_old_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
boundary_new_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
recent_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
linked_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
pending_a="$(python3 -c 'import uuid; print(uuid.uuid4())')"
old_b="$(python3 -c 'import uuid; print(uuid.uuid4())')"
run_id="$(python3 -c 'import uuid; print(uuid.uuid4())')"

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" --set tenant_b="$tenant_b" --set user_a="$user_a" \
  --set old_a="$old_a" --set boundary_old_a="$boundary_old_a" \
  --set boundary_new_a="$boundary_new_a" --set recent_a="$recent_a" \
  --set linked_a="$linked_a" --set pending_a="$pending_a" --set old_b="$old_b" \
  --set run_id="$run_id" <<'SQL'
INSERT INTO tenants (id, name, slug) VALUES
    (:'tenant_a'::uuid, 'Retention A', 'retention-a-' || replace(:'tenant_a', '-', '')),
    (:'tenant_b'::uuid, 'Retention B', 'retention-b-' || replace(:'tenant_b', '-', ''));

INSERT INTO users (id, tenant_id, email, password_hash, display_name)
VALUES (:'user_a'::uuid, :'tenant_a'::uuid, 'retention@example.invalid', 'not-a-secret', 'Retention');

INSERT INTO idempotency_keys (id, tenant_id, key, request_hash, response_status, response_body, created_at) VALUES
    (:'old_a'::uuid, :'tenant_a'::uuid, 'old-unlinked', repeat('a', 64), 200, '{"ok":true}', now() - interval '45 days'),
    (:'boundary_old_a'::uuid, :'tenant_a'::uuid, 'boundary-old', repeat('1', 64), 200, '{"ok":true}', now() - interval '30 days 1 hour'),
    (:'boundary_new_a'::uuid, :'tenant_a'::uuid, 'boundary-new', repeat('2', 64), 200, '{"ok":true}', now() - interval '29 days 23 hours'),
    (:'recent_a'::uuid, :'tenant_a'::uuid, 'recent-unlinked', repeat('b', 64), 200, '{"ok":true}', now() - interval '10 days'),
    (:'linked_a'::uuid, :'tenant_a'::uuid, 'old-ai-linked', repeat('c', 64), 200, '{"ok":true}', now() - interval '45 days'),
    (:'pending_a'::uuid, :'tenant_a'::uuid, 'old-incomplete', repeat('d', 64), NULL, NULL, now() - interval '45 days'),
    (:'old_b'::uuid, :'tenant_b'::uuid, 'old-other-tenant', repeat('e', 64), 200, '{"ok":true}', now() - interval '45 days');

INSERT INTO ai_agent_runs
    (id, tenant_id, created_by, provider, model, status, request_hash, idempotency_key_id)
VALUES
    (:'run_id'::uuid, :'tenant_a'::uuid, :'user_a'::uuid, 'test', 'test-model', 'PROCESSING', repeat('f', 64), :'linked_a'::uuid);
SQL

# --- Test 1: Dry-run function (should report 2 but not delete) ---
dry_run="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" <<'SQL'
SELECT public.arima_prune_idempotency_keys_dry_run(:'tenant_a'::uuid, interval '30 days', 100);
SQL
)"
[[ "$dry_run" == "2" ]] || { echo "dry-run returned $dry_run, expected 2" >&2; exit 1; }

# Verify no rows were deleted in dry-run
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" --set tenant_b="$tenant_b" --set linked_a="$linked_a" \
  --set old_b="$old_b" --set pending_a="$pending_a" <<'SQL'
SELECT
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'old-unlinked')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'boundary-old')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'boundary-new')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'linked_a'::uuid)::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'pending_a'::uuid)::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'old_b'::uuid)::text;
SQL
)"
[[ "$remaining" == "1|1|1|1|1|1" ]] || { echo "dry-run deleted rows: $remaining" >&2; exit 1; }

# --- Test 2: Actual pruning via original 0027 function (should delete 2) ---
pruned="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" <<'SQL'
SELECT public.arima_prune_idempotency_keys(:'tenant_a'::uuid, interval '30 days', 100);
SQL
)"
[[ "$pruned" == "2" ]] || { echo "pruned returned $pruned, expected 2" >&2; exit 1; }

# Verify correct rows remain after pruning
remaining="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" --set tenant_b="$tenant_b" --set linked_a="$linked_a" \
  --set old_b="$old_b" --set pending_a="$pending_a" <<'SQL'
SELECT
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'old-unlinked')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'boundary-old')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys
      WHERE tenant_id = :'tenant_a'::uuid AND key = 'boundary-new')::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'linked_a'::uuid)::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'pending_a'::uuid)::text || '|' ||
    (SELECT count(*) FROM idempotency_keys WHERE id = :'old_b'::uuid)::text;
SQL
)"
[[ "$remaining" == "0|0|1|1|1|1" ]] || { echo "unexpected remaining after prune: $remaining" >&2; exit 1; }

# --- Test 3: Dry-run function also rejects < 30 days ---
if psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT public.arima_prune_idempotency_keys_dry_run(:'tenant_a'::uuid, interval '29 days', 1);
SQL
then
  echo "dry-run: retention below 30 days was accepted" >&2
  exit 1
fi

# --- Test 4: Batch limit respected ---
extra_1="$(python3 -c 'import uuid; print(uuid.uuid4())')"
extra_2="$(python3 -c 'import uuid; print(uuid.uuid4())')"
extra_3="$(python3 -c 'import uuid; print(uuid.uuid4())')"

psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" --set extra_1="$extra_1" --set extra_2="$extra_2" --set extra_3="$extra_3" <<'SQL'
INSERT INTO idempotency_keys (id, tenant_id, key, request_hash, response_status, response_body, created_at) VALUES
    (:'extra_1'::uuid, :'tenant_a'::uuid, 'extra-1', repeat('x', 64), 200, '{"ok":true}', now() - interval '45 days'),
    (:'extra_2'::uuid, :'tenant_a'::uuid, 'extra-2', repeat('y', 64), 200, '{"ok":true}', now() - interval '45 days'),
    (:'extra_3'::uuid, :'tenant_a'::uuid, 'extra-3', repeat('z', 64), 200, '{"ok":true}', now() - interval '45 days');
SQL

# Prune with batch limit 2 (should only prune 2 of the 3)
batch_pruned="$(psql "$ARIMA_DB_ADMIN_URL" --no-psqlrc --quiet --tuples-only --no-align \
  --set tenant_a="$tenant_a" <<'SQL'
SELECT public.arima_prune_idempotency_keys(:'tenant_a'::uuid, interval '30 days', 2);
SQL
)"
[[ "$batch_pruned" == "2" ]] || { echo "batch prune returned $batch_pruned, expected 2" >&2; exit 1; }

# --- Test 5: Window guard: retention below 30 days must be rejected ---
if psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT public.arima_prune_idempotency_keys(:'tenant_a'::uuid, interval '29 days', 1);
SQL
then
  echo "retention below 30 days was accepted" >&2
  exit 1
fi

# Test dry-run function also rejects < 30 days
if psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT public.arima_prune_idempotency_keys_dry_run(:'tenant_a'::uuid, interval '29 days', 1);
SQL
then
  echo "dry-run: retention below 30 days was accepted" >&2
  exit 1
fi

# --- Test 6: Batch bound and tenant requirement guards (main function) ---
for args in "'$tenant_a'::uuid, interval '30 days', 0" "'$tenant_a'::uuid, interval '30 days', 1001" "NULL, interval '30 days', 1"; do
  if psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
    --command "SELECT public.arima_prune_idempotency_keys($args)" >/dev/null 2>&1; then
    echo "invalid prune arguments were accepted: $args" >&2
    exit 1
  fi
done

# Dry-run function guards
for args in "'$tenant_a'::uuid, interval '30 days', 0" "'$tenant_a'::uuid, interval '30 days', 1001" "NULL, interval '30 days', 1"; do
  if psql "$ARIMA_DB_ADMIN_URL" --set ON_ERROR_STOP=1 \
    --command "SELECT public.arima_prune_idempotency_keys_dry_run($args)" >/dev/null 2>&1; then
    echo "invalid dry-run arguments were accepted: $args" >&2
    exit 1
  fi
done

# --- Test 7: Runtime role must not execute the operator functions ---
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT public.arima_prune_idempotency_keys(:'tenant_a'::uuid, interval '30 days', 1);
SQL
then
  echo "runtime role executed the idempotency prune function" >&2
  exit 1
fi
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT public.arima_prune_idempotency_keys_dry_run(:'tenant_a'::uuid, interval '30 days', 1);
SQL
then
  echo "runtime role executed the dry-run function" >&2
  exit 1
fi
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_b="$tenant_b" --set old_b="$old_b" <<'SQL' >/dev/null 2>&1
BEGIN;
SELECT set_config('app.tenant_id', :'tenant_b', true);
DELETE FROM idempotency_keys WHERE id = :'old_b'::uuid;
COMMIT;
SQL
then
  echo "runtime role deleted idempotency evidence" >&2
  exit 1
fi

# --- Test 8: Runtime role must not read audit table ---
if psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 \
  --set tenant_a="$tenant_a" <<'SQL' >/dev/null 2>&1
SELECT count(*) FROM public.idempotency_prune_audit WHERE tenant_id = :'tenant_a'::uuid;
SQL
then
  echo "runtime role read the idempotency prune audit table" >&2
  exit 1
fi

echo "Idempotency retention qualification passed (dry-run, batch limits, original function preserved)."
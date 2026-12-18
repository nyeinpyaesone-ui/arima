#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_ENABLE_RECOVERY_SMOKE:?Set ARIMA_ENABLE_RECOVERY_SMOKE=1 only for an isolated CI/test database}"
[[ "$ARIMA_ENABLE_RECOVERY_SMOKE" == "1" ]] || { echo "Recovery smoke is disabled." >&2; exit 2; }
: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"

python3 - "$ARIMA_DB_ADMIN_URL" "$ARIMA_DB_NAME" <<'PY'
import ipaddress
import sys
from urllib.parse import urlsplit

raw_url, expected_database = sys.argv[1:]
def fail(message: str) -> None:
    print(message, file=sys.stderr)
    raise SystemExit(2)

try:
    parsed = urlsplit(raw_url)
    hostname = parsed.hostname
    port = parsed.port
except ValueError:
    fail("Recovery smoke requires a valid PostgreSQL URL for a loopback database.")

address = None
if hostname and hostname != "localhost":
    try:
        address = ipaddress.ip_address(hostname)
    except ValueError:
        pass

if parsed.scheme not in {"postgres", "postgresql"}:
    fail("Recovery smoke requires a postgres:// or postgresql:// URL.")
if parsed.query or parsed.fragment:
    fail("Recovery smoke does not accept URI query parameters or fragments.")
if parsed.path != f"/{expected_database}":
    fail("Recovery smoke URL database must exactly match ARIMA_DB_NAME.")
if hostname != "localhost" and (address is None or not address.is_loopback):
    fail("Recovery smoke is restricted to localhost/loopback PostgreSQL URLs.")
if port is not None and not 1 <= port <= 65535:
    fail("Recovery smoke URL contains an invalid PostgreSQL port.")
PY

case "$ARIMA_DB_NAME" in
  arima_ci|arima_rust_test|arima_dev) ;;
  *) echo "Refusing recovery smoke against unrecognized database: $ARIMA_DB_NAME" >&2; exit 2 ;;
esac

restore_db="${ARIMA_DB_NAME}_restore_${RANDOM}"
[[ "$restore_db" =~ ^[a-zA-Z0-9_]+$ ]] || exit 2
admin_url="${ARIMA_DB_ADMIN_URL%/*}/postgres"
restore_url="${ARIMA_DB_ADMIN_URL%/*}/$restore_db"
tmp_dir="$(mktemp -d)"
postgres_image='public.ecr.aws/docker/library/postgres:17-alpine@sha256:af0fdbc877fc571fd90e131fc083cd84b6ab35e2123a34192592c016cffb8428'
cleanup() {
  docker run --rm --network host -e DB_URL="$admin_url" -e RESTORE_DB="$restore_db" "$postgres_image" \
    sh -ec 'psql "$DB_URL" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS $RESTORE_DB WITH (FORCE)"' >/dev/null 2>&1 || true
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

docker run --rm --network host -e DB_URL="$ARIMA_DB_ADMIN_URL" -e ADMIN_URL="$admin_url" \
  -e RESTORE_URL="$restore_url" -e RESTORE_DB="$restore_db" \
  -v "$tmp_dir:/backup" "$postgres_image" sh -ec '
    source_version="$(psql "$DB_URL" -v ON_ERROR_STOP=1 -Atc "SELECT version_num FROM alembic_version")"
    test -n "$source_version"
    pg_dump --format=custom --no-owner --no-acl "$DB_URL" --file /backup/arima.dump
    psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$RESTORE_DB\""
    pg_restore --exit-on-error --no-owner --no-acl --dbname "$RESTORE_URL" /backup/arima.dump
    restored_version="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT version_num FROM alembic_version")"
    test "$restored_version" = "$source_version"
    outbox_rls="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT relrowsecurity::text || chr(124) || relforcerowsecurity::text FROM pg_class WHERE oid = to_regclass(\$\$integration_outbox\$\$)")"
    test "$outbox_rls" = "true|true"
    outbox_policy="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT count(*) FROM pg_policies WHERE schemaname = current_schema() AND tablename = \$\$integration_outbox\$\$ AND policyname = \$\$tenant_scope_integration_outbox\$\$")"
    test "$outbox_policy" = "1"
    pending_index="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT count(*) FROM pg_indexes WHERE schemaname = current_schema() AND indexname = \$\$ix_outbox_pending\$\$")"
    test "$pending_index" = "1"
  '
echo "Backup/restore and outbox RLS/index smoke passed; restored Alembic revision matches source."

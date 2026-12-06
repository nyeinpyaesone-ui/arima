#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
MIGRATION="$ROOT_DIR/supabase/migrations/20261206000100_harden_rls_auto_enable_acl.sql"
SQL_TEST="$ROOT_DIR/supabase/tests/rls_auto_enable_acl.test.sql"

if [[ ! -f "$MIGRATION" || ! -f "$SQL_TEST" ]]; then
  echo "Supabase RLS ACL migration is not part of this checkout; skipping fixture."
  exit 0
fi

: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${ARIMA_RLS_ACL_ALLOW_DISPOSABLE:?Set ARIMA_RLS_ACL_ALLOW_DISPOSABLE=1 only for a disposable PostgreSQL cluster}"
[[ "$ARIMA_RLS_ACL_ALLOW_DISPOSABLE" == "1" ]] || { echo "Refusing ACL fixture without explicit disposable-cluster opt-in." >&2; exit 2; }

case "$ARIMA_DB_NAME" in
  arima_dev|arima_rust_test) ;;
  *) echo "Refusing Supabase ACL fixture from unrecognized database: $ARIMA_DB_NAME" >&2; exit 2 ;;
esac

python3 - "$ARIMA_DB_ADMIN_URL" "$ARIMA_DB_NAME" <<'PY'
import ipaddress
import sys
from urllib.parse import urlsplit

raw_url, expected_database = sys.argv[1:]
try:
    parsed = urlsplit(raw_url)
    hostname = parsed.hostname
    port = parsed.port
except ValueError:
    raise SystemExit("RLS ACL fixture requires a valid loopback PostgreSQL URL.")
address = None
if hostname and hostname != "localhost":
    try:
        address = ipaddress.ip_address(hostname)
    except ValueError:
        pass
if parsed.scheme not in {"postgres", "postgresql"}:
    raise SystemExit("RLS ACL fixture requires a PostgreSQL URL.")
if parsed.query or parsed.fragment or parsed.path != f"/{expected_database}":
    raise SystemExit("RLS ACL fixture rejects URL overrides or unexpected database paths.")
if hostname != "localhost" and (address is None or not address.is_loopback):
    raise SystemExit("RLS ACL fixture is restricted to localhost/loopback PostgreSQL.")
if port is not None and not 1 <= port <= 65535:
    raise SystemExit("RLS ACL fixture URL has an invalid port.")
PY

fixture_db="arima_rls_acl_${RANDOM}"
admin_url="${ARIMA_DB_ADMIN_URL%/*}/postgres"
fixture_url="${ARIMA_DB_ADMIN_URL%/*}/$fixture_db"
roles_created=0
database_created=0

cleanup() {
  if [[ "$database_created" == "1" ]]; then
    psql "$admin_url" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"$fixture_db\" WITH (FORCE)" >/dev/null 2>&1 || true
  fi
  if [[ "$roles_created" == "1" ]]; then
    psql "$admin_url" -v ON_ERROR_STOP=1 -c "DROP ROLE IF EXISTS service_role, authenticated, anon, postgres" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

psql "$admin_url" -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$fixture_db\""
database_created=1

psql "$fixture_url" -v ON_ERROR_STOP=1 <<'SQL'
DO $roles$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM pg_catalog.pg_roles
        WHERE rolname IN ('postgres', 'anon', 'authenticated', 'service_role')
    ) THEN
        RAISE EXCEPTION
            'ACL fixture requires a fresh disposable PostgreSQL cluster; refusing to alter existing roles';
    END IF;

    CREATE ROLE postgres SUPERUSER NOLOGIN;
    CREATE ROLE anon NOLOGIN;
    CREATE ROLE authenticated NOLOGIN;
    CREATE ROLE service_role NOLOGIN;
END
$roles$;

CREATE FUNCTION public.rls_auto_enable()
RETURNS event_trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog
AS $function$
DECLARE
    command record;
BEGIN
    FOR command IN
        SELECT * FROM pg_catalog.pg_event_trigger_ddl_commands()
    LOOP
        IF command.command_tag = 'CREATE TABLE'
           AND command.schema_name = 'public' THEN
            EXECUTE pg_catalog.format(
                'ALTER TABLE %s ENABLE ROW LEVEL SECURITY',
                command.object_identity
            );
        END IF;
    END LOOP;
END
$function$;

ALTER FUNCTION public.rls_auto_enable() OWNER TO postgres;

CREATE EVENT TRIGGER ensure_rls
ON ddl_command_end
WHEN TAG IN ('CREATE TABLE')
EXECUTE FUNCTION public.rls_auto_enable();

ALTER EVENT TRIGGER ensure_rls OWNER TO postgres;

GRANT EXECUTE ON FUNCTION public.rls_auto_enable()
TO PUBLIC, anon, authenticated, service_role;
SQL
roles_created=1

psql "$fixture_url" -v ON_ERROR_STOP=1 -f "$MIGRATION"
psql "$fixture_url" -v ON_ERROR_STOP=1 -f "$SQL_TEST"

echo "Supabase RLS ACL migration and transactional event-trigger test passed on disposable PostgreSQL."

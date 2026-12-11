#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
MIGRATION="$ROOT_DIR/supabase/migrations/20261201181859_arima_tenant_claim_hook.sql"
MIGRATION_SERVICE_ROLE_ACL="$ROOT_DIR/supabase/migrations/20261212000000_revoke_service_role_tenant_hook_execute.sql"
SQL_TEST="$ROOT_DIR/supabase/tests/database/arima_tenant_claim_hook.test.sql"

[[ -f "$MIGRATION" ]] || { echo "Tenant-claim hook migration is missing." >&2; exit 1; }
[[ -f "$SQL_TEST" ]] || { echo "Tenant-claim hook SQL test is missing." >&2; exit 1; }
[[ -f "$MIGRATION_SERVICE_ROLE_ACL" ]] || { echo "Tenant-hook service-role ACL migration is missing." >&2; exit 1; }

: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${ARIMA_SUPABASE_HOOK_ALLOW_DISPOSABLE:?Set ARIMA_SUPABASE_HOOK_ALLOW_DISPOSABLE=1 only for a disposable PostgreSQL cluster}"
[[ "$ARIMA_SUPABASE_HOOK_ALLOW_DISPOSABLE" == "1" ]] || {
  echo "Refusing tenant-hook fixture without explicit disposable-cluster opt-in." >&2
  exit 2
}

case "$ARIMA_DB_NAME" in
  arima_dev|arima_rust_test) ;;
  *) echo "Refusing tenant-hook fixture from unrecognized database: $ARIMA_DB_NAME" >&2; exit 2 ;;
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
    raise SystemExit("Tenant-hook fixture requires a valid loopback PostgreSQL URL.")

address = None
if hostname and hostname != "localhost":
    try:
        address = ipaddress.ip_address(hostname)
    except ValueError:
        pass

if parsed.scheme not in {"postgres", "postgresql"}:
    raise SystemExit("Tenant-hook fixture requires a PostgreSQL URL.")
if parsed.query or parsed.fragment or parsed.path != f"/{expected_database}":
    raise SystemExit("Tenant-hook fixture rejects URL overrides or unexpected database paths.")
if hostname != "localhost" and (address is None or not address.is_loopback):
    raise SystemExit("Tenant-hook fixture is restricted to localhost/loopback PostgreSQL.")
if port is not None and not 1 <= port <= 65535:
    raise SystemExit("Tenant-hook fixture URL has an invalid port.")
PY

fixture_db="arima_tenant_hook_${RANDOM}"
admin_url="${ARIMA_DB_ADMIN_URL%/*}/postgres"
fixture_url="${ARIMA_DB_ADMIN_URL%/*}/$fixture_db"
roles_created=0
database_created=0

cleanup() {
  if [[ "$database_created" == "1" ]]; then
    psql "$admin_url" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"$fixture_db\" WITH (FORCE)" >/dev/null 2>&1 || true
  fi
  if [[ "$roles_created" == "1" ]]; then
    psql "$admin_url" -v ON_ERROR_STOP=1 -c "DROP ROLE IF EXISTS postgres, supabase_auth_admin, service_role, authenticated, anon" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

psql "$admin_url" -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$fixture_db\""
database_created=1

psql "$fixture_url" -v ON_ERROR_STOP=1 <<'SQL'
BEGIN;

DO $roles$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM pg_catalog.pg_roles
        WHERE rolname IN ('postgres', 'anon', 'authenticated', 'service_role', 'supabase_auth_admin')
    ) THEN
        RAISE EXCEPTION
            'tenant-hook fixture requires a fresh disposable PostgreSQL cluster; refusing to alter existing roles';
    END IF;

    CREATE ROLE postgres NOLOGIN SUPERUSER;
    CREATE ROLE anon NOLOGIN NOBYPASSRLS;
    CREATE ROLE authenticated NOLOGIN NOBYPASSRLS;
    CREATE ROLE service_role NOLOGIN BYPASSRLS;
    CREATE ROLE supabase_auth_admin NOLOGIN NOBYPASSRLS;
END
$roles$;

CREATE SCHEMA auth;
CREATE TABLE auth.users (
    id uuid PRIMARY KEY
);

COMMIT;
SQL
roles_created=1

psql "$fixture_url" -v ON_ERROR_STOP=1 -f "$MIGRATION"
# Supabase owns the hosted hook function as postgres; mirror that owner in the fixture.
psql "$fixture_url" -v ON_ERROR_STOP=1 -c "ALTER FUNCTION public.custom_access_token_hook(jsonb) OWNER TO postgres"
# Reproduce the explicit Supabase platform grant observed on the hosted function.
psql "$fixture_url" -v ON_ERROR_STOP=1 -c "GRANT EXECUTE ON FUNCTION public.custom_access_token_hook(jsonb) TO service_role"
psql "$fixture_url" -v ON_ERROR_STOP=1 -f "$MIGRATION_SERVICE_ROLE_ACL"
psql "$fixture_url" -v ON_ERROR_STOP=1 -f "$SQL_TEST"

echo "Supabase tenant-claim hook migration and fail-closed SQL tests passed on disposable PostgreSQL."

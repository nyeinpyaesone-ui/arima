#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_ENABLE_RECOVERY_SMOKE:?Set ARIMA_ENABLE_RECOVERY_SMOKE=1 only for an isolated CI/test database}"
[[ "$ARIMA_ENABLE_RECOVERY_SMOKE" == "1" ]] || { echo "Recovery smoke is disabled." >&2; exit 2; }
: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"

case "$ARIMA_DB_NAME" in
  arima_rust_test|arima_dev) ;;
  *) echo "Refusing recovery smoke against unrecognized database: $ARIMA_DB_NAME" >&2; exit 2 ;;
esac

restore_db="${ARIMA_DB_NAME}_restore_${RANDOM}"
[[ "$restore_db" =~ ^[a-zA-Z0-9_]+$ ]] || exit 2
admin_url="${ARIMA_DB_ADMIN_URL%/*}/postgres"
restore_url="${ARIMA_DB_ADMIN_URL%/*}/$restore_db"
tmp_dir="$(mktemp -d)"
cleanup() {
  psql "$admin_url" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"$restore_db\" WITH (FORCE)" >/dev/null 2>&1 || true
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

pg_dump --format=custom --no-owner --no-acl "$ARIMA_DB_ADMIN_URL" --file "$tmp_dir/arima.dump"
psql "$admin_url" -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$restore_db\""
pg_restore --exit-on-error --no-owner --no-acl --dbname "$restore_url" "$tmp_dir/arima.dump"

version="$(psql "$restore_url" -v ON_ERROR_STOP=1 -Atc 'SELECT version_num FROM alembic_version')"
[[ "$version" == "0005_inventory_core" ]] || { echo "Restored migration version mismatch: $version" >&2; exit 1; }
psql "$restore_url" -v ON_ERROR_STOP=1 -Atc "SELECT count(*) FROM pg_tables WHERE schemaname='public' AND tablename IN ('tenants','accounts','journal_entries','stock_balances','stock_movements')" | grep -qx '5'
echo "Backup/restore smoke passed; restored schema at $version."

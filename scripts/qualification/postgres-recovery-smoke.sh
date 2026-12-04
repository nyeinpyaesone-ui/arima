#!/usr/bin/env bash
set -Eeuo pipefail

: "${ARIMA_ENABLE_RECOVERY_SMOKE:?Set ARIMA_ENABLE_RECOVERY_SMOKE=1 only for an isolated CI/test database}"
[[ "$ARIMA_ENABLE_RECOVERY_SMOKE" == "1" ]] || { echo "Recovery smoke is disabled." >&2; exit 2; }
: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"

case "$ARIMA_DB_NAME" in
  arima_ci|arima_rust_test|arima_dev) ;;
  *) echo "Refusing recovery smoke against unrecognized database: $ARIMA_DB_NAME" >&2; exit 2 ;;
esac

case "$ARIMA_DB_ADMIN_URL" in
  postgres://*@127.0.0.1:*/*|postgres://*@localhost:*/*) ;;
  *) echo "Recovery smoke is restricted to a local isolated PostgreSQL service." >&2; exit 2 ;;
esac

restore_db="${ARIMA_DB_NAME}_restore_${RANDOM}"
[[ "$restore_db" =~ ^[a-zA-Z0-9_]+$ ]] || exit 2
admin_url="${ARIMA_DB_ADMIN_URL%/*}/postgres"
restore_url="${ARIMA_DB_ADMIN_URL%/*}/$restore_db"
tmp_dir="$(mktemp -d)"
cleanup() {
  docker run --rm --network host -e DB_URL="$admin_url" -e RESTORE_DB="$restore_db" postgres:18-alpine \
    sh -ec 'psql "$DB_URL" -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS $RESTORE_DB WITH (FORCE)"' >/dev/null 2>&1 || true
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

docker run --rm --network host -e DB_URL="$ARIMA_DB_ADMIN_URL" -e ADMIN_URL="$admin_url" \
  -e RESTORE_URL="$restore_url" -e RESTORE_DB="$restore_db" \
  -v "$tmp_dir:/backup" postgres:18-alpine sh -ec '
    pg_dump --format=custom --no-owner --no-acl "$DB_URL" --file /backup/arima.dump
    psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$RESTORE_DB\""
    pg_restore --exit-on-error --no-owner --no-acl --dbname "$RESTORE_URL" /backup/arima.dump
    version="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT version_num FROM alembic_version")"
    test "$version" = "0018_fin_doc_immutable"
    outbox_rls="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT relrowsecurity::text || chr(124) || relforcerowsecurity::text FROM pg_class WHERE oid = to_regclass(\\$\\$integration_outbox\\$\\$)")"
    test "$outbox_rls" = "true|true"
    outbox_policy="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT count(*) FROM pg_policies WHERE schemaname = current_schema() AND tablename = \\$\\$integration_outbox\\$\\$ AND policyname = \\$\\$tenant_scope_integration_outbox\\$\\$")"
    test "$outbox_policy" = "1"
    pending_index="$(psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -Atc "SELECT count(*) FROM pg_indexes WHERE schemaname = current_schema() AND indexname = \\$\\$ix_outbox_pending\\$\\$")"
    test "$pending_index" = "1"
  '
echo "PostgreSQL backup/restore and outbox persistence schema smoke passed at 0018_fin_doc_immutable."

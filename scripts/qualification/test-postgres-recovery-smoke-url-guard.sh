#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$ROOT_DIR/scripts/qualification/postgres-recovery-smoke.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

cat > "$tmp_dir/docker" <<'DOCKER'
#!/usr/bin/env bash
: "${DOCKER_INVOKED_MARKER:?}"
touch "$DOCKER_INVOKED_MARKER"
exit 99
DOCKER
chmod +x "$tmp_dir/docker"

set +e
PATH="$tmp_dir:$PATH" \
DOCKER_INVOKED_MARKER="$tmp_dir/docker-invoked" \
ARIMA_ENABLE_RECOVERY_SMOKE=1 \
ARIMA_DB_NAME=arima_dev \
ARIMA_DB_ADMIN_URL='postgresql://admin:password@localhost:5432/arima_dev?host=remote.example' \
  bash "$SCRIPT" >"$tmp_dir/query-output" 2>&1
query_status=$?
set -e

[[ "$query_status" -eq 2 ]] || {
  cat "$tmp_dir/query-output" >&2
  echo "Expected query-override URL to be rejected with exit status 2; got $query_status." >&2
  exit 1
}
[[ ! -e "$tmp_dir/docker-invoked" ]] || {
  echo "Docker was invoked for a URL containing a libpq host override." >&2
  exit 1
}
grep -q "does not accept URI query parameters" "$tmp_dir/query-output" || {
  cat "$tmp_dir/query-output" >&2
  echo "Expected explicit query-parameter rejection message." >&2
  exit 1
}

set +e
PATH="$tmp_dir:$PATH" \
DOCKER_INVOKED_MARKER="$tmp_dir/docker-invoked" \
ARIMA_ENABLE_RECOVERY_SMOKE=1 \
ARIMA_DB_NAME=arima_dev \
ARIMA_DB_ADMIN_URL='postgresql://admin:password@localhost:5432/arima_dev' \
  bash "$SCRIPT" >"$tmp_dir/local-output" 2>&1
local_status=$?
set -e

[[ "$local_status" -eq 99 ]] || {
  cat "$tmp_dir/local-output" >&2
  echo "Expected query-free localhost URL to pass validation and reach Docker; got $local_status." >&2
  exit 1
}
[[ -e "$tmp_dir/docker-invoked" ]] || {
  echo "Query-free localhost URL was rejected before Docker." >&2
  exit 1
}

echo "Recovery smoke URL guard tests passed."

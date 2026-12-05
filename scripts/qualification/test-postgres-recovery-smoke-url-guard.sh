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

expect_rejected() {
  local label="$1" url="$2"
  local marker="$tmp_dir/$label-docker-invoked"
  local output="$tmp_dir/$label-output"
  local status=0
  PATH="$tmp_dir:$PATH" \
  DOCKER_INVOKED_MARKER="$marker" \
  ARIMA_ENABLE_RECOVERY_SMOKE=1 \
  ARIMA_DB_NAME=arima_dev \
  ARIMA_DB_ADMIN_URL="$url" \
    bash "$SCRIPT" >"$output" 2>&1 || status=$?
  [[ "$status" -eq 2 ]] || {
    cat "$output" >&2
    echo "Expected $label URL to be rejected with exit status 2; got $status." >&2
    exit 1
  }
  [[ ! -e "$marker" ]] || {
    echo "Docker was invoked for rejected $label URL." >&2
    exit 1
  }
}

expect_rejected query-override 'postgres://admin:password@localhost:5432/arima_dev?host=remote.example'
expect_rejected remote-host 'postgres://admin:password@db.example.com:5432/arima_dev'
expect_rejected mismatched-database 'postgres://admin:password@localhost:5432/postgres'
expect_rejected fragment 'postgres://admin:password@localhost:5432/arima_dev#remote'
expect_rejected unsupported-scheme 'mysql://admin:password@localhost:5432/arima_dev'
expect_rejected invalid-port 'postgres://admin:password@localhost:70000/arima_dev'
expect_rejected userinfo-host-spoof 'postgres://localhost@db.example.com:5432/arima_dev'

expect_loopback_accepted() {
  local label="$1" url="$2"
  local marker="$tmp_dir/$label-docker-invoked"
  local output="$tmp_dir/$label-output"
  local status=0
  PATH="$tmp_dir:$PATH" \
  DOCKER_INVOKED_MARKER="$marker" \
  ARIMA_ENABLE_RECOVERY_SMOKE=1 \
  ARIMA_DB_NAME=arima_dev \
  ARIMA_DB_ADMIN_URL="$url" \
    bash "$SCRIPT" >"$output" 2>&1 || status=$?
  [[ "$status" -eq 99 ]] || {
    cat "$output" >&2
    echo "Expected $label loopback URL to pass validation and reach Docker; got $status." >&2
    exit 1
  }
  [[ -e "$marker" ]] || {
    echo "Docker was not invoked for accepted $label loopback URL." >&2
    exit 1
  }
}

expect_loopback_accepted localhost 'postgres://admin:password@localhost:5432/arima_dev'
expect_loopback_accepted ipv4-loopback 'postgres://admin:password@127.0.0.1:5432/arima_dev'
expect_loopback_accepted ipv6-loopback 'postgres://admin:password@[::1]:5432/arima_dev'

echo "Recovery smoke URL guard tests passed."

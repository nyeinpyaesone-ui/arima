#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

: "${ARIMA_COMPOSE_PROJECT_NAME:?Set ARIMA_COMPOSE_PROJECT_NAME to the isolated Compose project under test}"
ENV_FILE="$ROOT_DIR/.devcontainer/.env"
COMPOSE_FILE="$ROOT_DIR/.devcontainer/compose.yaml"

compose() {
  docker compose --project-name "$ARIMA_COMPOSE_PROJECT_NAME" \
    --env-file "$ENV_FILE" --file "$COMPOSE_FILE" "$@"
}

app1_stopped=0
restore_app1() {
  if [[ "$app1_stopped" -eq 1 ]]; then
    compose start app-1 >/dev/null 2>&1 || true
    ARIMA_COMPOSE_PROJECT_NAME="$ARIMA_COMPOSE_PROJECT_NAME" bash scripts/arima-rust.sh start >/dev/null 2>&1 || true
  fi
}
trap restore_app1 EXIT

probe_direct() {
  local service="$1"
  compose exec -T "$service" python3 -c '
from urllib.request import urlopen
with urlopen("http://127.0.0.1:8000/health/ready", timeout=3) as response:
    if response.status != 200:
        raise SystemExit(f"unexpected readiness status: {response.status}")
'
}

probe_proxy() {
  local label="$1" headers upstream
  headers="$(mktemp)"
  for attempt in $(seq 1 20); do
    if curl --fail --silent --show-error --max-time 4 \
      --dump-header "$headers" --output /dev/null \
      http://127.0.0.1:8080/health/ready; then
      upstream="$(awk 'tolower($1) == "x-arima-upstream:" { gsub(/\r/, "", $2); value=$2 } END { print value }' "$headers")"
      rm -f "$headers"
      [[ -n "$upstream" ]] || {
        echo "Nginx omitted X-Arima-Upstream during $label." >&2
        return 1
      }
      printf 'Nginx readiness passed (%s; upstream=%s).\n' "$label" "$upstream"
      return 0
    fi
    sleep 1
  done
  cat "$headers" >&2 || true
  rm -f "$headers"
  echo "Nginx readiness failed during $label." >&2
  return 1
}

echo "Checking both API instances directly..."
probe_direct app-1
probe_direct app-2
probe_proxy "both instances available"

echo "Stopping app-1 and verifying Nginx retries through app-2..."
compose stop app-1
app1_stopped=1
probe_proxy "app-1 stopped; app-2 must serve readiness"

echo "Restoring app-1 and verifying both instances recover..."
compose start app-1
# Starting a Dev Container restarts its sleep process, not the API child.
# Re-run the managed start command to launch the release binary in both apps.
ARIMA_COMPOSE_PROJECT_NAME="$ARIMA_COMPOSE_PROJECT_NAME" bash scripts/arima-rust.sh start
app1_stopped=0
probe_direct app-1
probe_direct app-2
compose exec -T nginx nginx -t
probe_proxy "both instances restored"

echo "Nginx dual-instance routing and single-instance failover qualification passed."

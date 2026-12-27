#!/usr/bin/env bash
set -Eeuo pipefail

# Step-by-step local/GitHub-hosted lifecycle check for the opt-in Redis cache
# Compose service. This starts an isolated project, verifies the container
# hardening and startup cache configuration, runs the shared cache/Streams
# qualification and removes the container even on failure.

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

COMPOSE_FILE="$ROOT_DIR/.devcontainer/compose.yaml"
QUALIFICATION_SCRIPT="$ROOT_DIR/scripts/qualification/redis-cache-qualification.sh"
PROJECT_NAME="arima-redis-smoke-$$"

die() { printf 'error: %s\n' "$*" >&2; exit 1; }
step() { printf '[step %s/9] %s\n' "$1" "$2"; }

RUNTIME="${ARIMA_CONTAINER_RUNTIME:-}"
COMPOSE_CMD=()
container_id=""

resolve_runtime() {
  if [[ -z "$RUNTIME" ]]; then
    if command -v docker >/dev/null 2>&1 && docker compose version >/dev/null 2>&1; then
      RUNTIME=docker
    elif command -v podman >/dev/null 2>&1; then
      RUNTIME=podman
    else
      die "Docker Engine with Compose v2 or Podman with a Compose provider is required."
    fi
  fi
  case "$RUNTIME" in
    docker)
      command -v docker >/dev/null 2>&1 || die "Docker Engine is required."
      docker compose version >/dev/null 2>&1 || die "Docker Compose v2 is required."
      COMPOSE_CMD=(docker compose)
      ;;
    podman)
      command -v podman >/dev/null 2>&1 || die "Podman is required."
      if podman compose version >/dev/null 2>&1; then
        COMPOSE_CMD=(podman compose)
      elif command -v podman-compose >/dev/null 2>&1 && podman-compose --version >/dev/null 2>&1; then
        COMPOSE_CMD=(podman-compose)
      else
        die "Podman Compose provider (podman compose or podman-compose) is required."
      fi
      ;;
    *)
      die "ARIMA_CONTAINER_RUNTIME must be 'docker' or 'podman'."
      ;;
  esac
}

tmp_dir="$(mktemp -d)"
env_file="$tmp_dir/compose.env"
container_created=0

cleanup() {
  local status=$?
  trap - EXIT
  if [[ "$container_created" -eq 1 ]]; then
    printf '[cleanup] Removing isolated Redis container project %s\n' "$PROJECT_NAME" >&2
    if [[ "$RUNTIME" == "docker" ]]; then
      "${COMPOSE_CMD[@]}" --project-name "$PROJECT_NAME" --env-file "$env_file" --file "$COMPOSE_FILE" \
        down --volumes --remove-orphans >/dev/null 2>&1 || true
    else
      if [[ -n "$container_id" ]]; then
        "$RUNTIME" rm --force "$container_id" >/dev/null 2>&1 || true
      fi
      "$RUNTIME" network rm "${PROJECT_NAME}_default" >/dev/null 2>&1 || true
    fi
  fi
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT

compose() {
  "${COMPOSE_CMD[@]}" --project-name "$PROJECT_NAME" --env-file "$env_file" --file "$COMPOSE_FILE" "$@"
}

resolve_runtime

step 1 "Preflight container runtime, Compose provider and Python 3"
command -v python3 >/dev/null 2>&1 || die "python3 is required to select an ephemeral loopback port."
if [[ "$RUNTIME" == "docker" ]]; then
  docker info >/dev/null || die "Docker daemon is not reachable."
else
  podman info >/dev/null || die "Podman is not usable (rootless user namespaces/daemon unavailable)."
fi
test -f "$QUALIFICATION_SCRIPT" || die "Missing qualification script: $QUALIFICATION_SCRIPT"

step 2 "Prepare isolated non-secret Compose environment and ephemeral loopback port"
host_port="$(python3 - <<'PY'
import socket
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    print(sock.getsockname()[1])
PY
)"
cat > "$env_file" <<EOF
ARIMA_DB_NAME=arima_redis_smoke
ARIMA_DB_HOST_PORT=5432
ARIMA_DB_ADMIN_USER=arima_admin
ARIMA_DB_ADMIN_PASSWORD=redis-smoke-placeholder-admin-credential
ARIMA_DB_RUNTIME_USER=arima_runtime
ARIMA_DB_RUNTIME_PASSWORD=redis-smoke-placeholder-runtime-credential
ARIMA_DB_MIGRATOR_USER=arima_migrator
ARIMA_DB_MIGRATOR_PASSWORD=redis-smoke-placeholder-migrator-credential
ARIMA_DB_OUTBOX_PASSWORD=redis-smoke-placeholder-outbox-credential
ARIMA_DB_AI_USER=arima_ai
ARIMA_DB_AI_PASSWORD=
ARIMA_REDIS_HOST_PORT=$host_port
EOF
chmod 600 "$env_file"

step 3 "Validate Compose model for the isolated project"
if [[ "$RUNTIME" == "docker" ]]; then
  compose config --quiet
else
  compose config >/dev/null
fi

step 4 "Start the opt-in redis profile container"
compose up --detach --no-build --no-deps redis
container_created=1
container_id="$("$RUNTIME" ps -aq \
  --filter "label=com.docker.compose.project=$PROJECT_NAME" \
  --filter "label=com.docker.compose.service=redis" | sed -n '1p')"
[[ -n "$container_id" ]] || die "Redis container was not created."

step 5 "Wait for container health and PING"
for attempt in $(seq 1 30); do
  status="$("$RUNTIME" inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$container_id" 2>/dev/null || true)"
  if [[ "$status" == "healthy" ]]; then
    break
  fi
  if [[ "$status" == "exited" || "$status" == "dead" || -z "$status" ]]; then
    "$RUNTIME" logs "$container_id" >&2 || true
    die "Redis container stopped before becoming healthy (status: ${status:-missing})."
  fi
  if [[ "$attempt" -eq 30 ]]; then
    "$RUNTIME" logs "$container_id" >&2 || true
    die "Redis container did not become healthy (last status: ${status:-missing})."
  fi
  sleep 1
done
test "$("$RUNTIME" exec "$container_id" redis-cli --raw PING)" = "PONG"

step 6 "Verify container isolation, resource bounds, logging and loopback port"
test "$("$RUNTIME" inspect --format '{{.Config.User}}' "$container_id")" = "999:999"
test "$("$RUNTIME" inspect --format '{{.HostConfig.ReadonlyRootfs}}' "$container_id")" = "true"
test "$("$RUNTIME" inspect --format '{{.HostConfig.Init}}' "$container_id")" = "true"
test "$("$RUNTIME" inspect --format '{{.HostConfig.Memory}}' "$container_id")" = "100663296"
test "$("$RUNTIME" inspect --format '{{.HostConfig.PidsLimit}}' "$container_id")" = "64"
test "$("$RUNTIME" inspect --format '{{.HostConfig.RestartPolicy.Name}}' "$container_id")" = "no"
security_opt="$("$RUNTIME" inspect --format '{{json .HostConfig.SecurityOpt}}' "$container_id")"
[[ "$security_opt" == *"no-new-privileges"* ]] || die "Container is missing no-new-privileges."
cap_drop="$("$RUNTIME" inspect --format '{{json .HostConfig.CapDrop}}' "$container_id")"
[[ "$cap_drop" == *"ALL"* ]] || die "Container is missing cap_drop ALL."
tmpfs="$("$RUNTIME" inspect --format '{{json .HostConfig.Tmpfs}}' "$container_id")"
[[ "$tmpfs" == *'"/data"'* && "$tmpfs" == *"size=8m"* ]] || die "Container /data tmpfs is not bounded as expected."
data_mount_types="$("$RUNTIME" inspect --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Type}}{{end}}{{end}}' "$container_id")"
# Docker Compose records the service-level tmpfs shorthand in HostConfig.Tmpfs
# (asserted above) but does not always list it in .Mounts; podman exposes it
# via .Mounts. Accept either runtime's evidence; the volume-mount assertion
# below still rejects any persistent /data.
[[ -z "$data_mount_types" || "$data_mount_types" == "tmpfs" ]] || die "Container /data is not a tmpfs mount."
volume_mounts="$("$RUNTIME" inspect --format '{{range .Mounts}}{{if eq .Type "volume"}}{{.Destination}} {{end}}{{end}}' "$container_id")"
test -z "$volume_mounts" || die "Redis container must not have persistent volume mounts: $volume_mounts"
labels="$("$RUNTIME" inspect --format '{{json .Config.Labels}}' "$container_id")"
[[ "$labels" == *'"arima.role":"optional-cache"'* && "$labels" == *'"arima.durability":"ephemeral"'* ]] || die "Redis container labels are missing."
test "$("$RUNTIME" inspect --format '{{.HostConfig.LogConfig.Type}}' "$container_id")" = "json-file"
log_options="$("$RUNTIME" inspect --format '{{json .HostConfig.LogConfig.Config}}' "$container_id")"
[[ "$log_options" == *'"max-size":"10m"'* && "$log_options" == *'"max-file":"3"'* ]] || die "Redis container log bounds are missing."
port_binding="$("$RUNTIME" port "$container_id" 6379/tcp 2>/dev/null | sed -n '1p' || true)"
test "$port_binding" = "127.0.0.1:${host_port}" || die "Redis port is not bound to 127.0.0.1:${host_port}: ${port_binding:-missing}"

step 7 "Verify Redis startup configuration and cache/Streams behavior"
REDIS_CONTAINER_RUNTIME="$RUNTIME" \
  REDIS_CONTAINER_ID="$container_id" \
  REDIS_EXPECT_SINGLE_DB=1 \
  REDIS_EXPECT_LAZY_EVICTION=1 \
  REDIS_EXPECT_PERFORMANCE=1 \
  REDIS_EXPECT_HARDENED_COMMANDS=1 \
  REDIS_EXPECT_DIR=/data \
  REDIS_EXPECT_MAXCLIENTS=256 \
  bash "$QUALIFICATION_SCRIPT"

step 8 "Confirm container has no persistent writes and can be stopped cleanly"
test "$("$RUNTIME" inspect --format '{{.State.Status}}' "$container_id")" = "running"
"$RUNTIME" stop --time 10 "$container_id" >/dev/null
test "$("$RUNTIME" inspect --format '{{.State.Status}}' "$container_id")" = "exited"

step 9 "Remove the isolated container and temporary environment"
if [[ "$RUNTIME" == "docker" ]]; then
  compose down --volumes --remove-orphans >/dev/null
else
  "$RUNTIME" rm --force "$container_id" >/dev/null
  "$RUNTIME" network rm "${PROJECT_NAME}_default" >/dev/null 2>&1 || true
fi
container_created=0
rm -rf "$tmp_dir"
trap - EXIT

echo "Redis container lifecycle smoke passed."

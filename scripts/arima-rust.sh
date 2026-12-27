#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ENV_FILE="$ROOT_DIR/.devcontainer/.env"
COMPOSE_FILE="$ROOT_DIR/.devcontainer/compose.yaml"
MANIFEST="rust-api/Cargo.toml"

usage() {
  cat <<'EOF'
Usage: scripts/arima-rust.sh <command>

Environment:
  ARIMA_CONTAINER_RUNTIME  Force docker or podman (default: auto-detect)

Commands:
  setup   Prepare local credentials, PostgreSQL roles, migrations and checks
  build   Build the Rust API release binary in app-1
  check   Run Rust fmt, Clippy and PostgreSQL-backed tests
  run     Run one foreground Rust API process in app-1
  start   Start/restart both built API instances behind Nginx
  up      Setup, build and start both Rust API instances behind Nginx
  logs    Follow API and Nginx logs
  down    Stop API and Nginx containers; preserve the PostgreSQL volume
  redis-up    Start the opt-in loopback Redis cache profile (non-persistent)
  redis-check Qualify the running Redis cache/Streams configuration
  redis-down  Stop and remove the opt-in Redis cache container
EOF
}

die() { printf 'error: %s\n' "$*" >&2; exit 1; }

RUNTIME="${ARIMA_CONTAINER_RUNTIME:-}"
COMPOSE_CMD=()

resolve_runtime() {
  [[ -n "${COMPOSE_CMD[0]:-}" ]] && return 0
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
      docker info >/dev/null || die "Docker daemon is not reachable."
      COMPOSE_CMD=(docker compose)
      ;;
    podman)
      command -v podman >/dev/null 2>&1 || die "Podman is required."
      podman info >/dev/null || die "Podman is not usable (rootless user namespaces/daemon unavailable)."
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

compose() {
  resolve_runtime
  [[ -f "$ENV_FILE" ]] || die "Missing $ENV_FILE; run the setup command first."
  local -a project_args=()
  if [[ -n "${ARIMA_COMPOSE_PROJECT_NAME:-}" ]]; then
    project_args+=(--project-name "$ARIMA_COMPOSE_PROJECT_NAME")
  fi
  "${COMPOSE_CMD[@]}" "${project_args[@]}" --env-file "$ENV_FILE" --file "$COMPOSE_FILE" "$@"
}

prepare() {
  if [[ ! -f "$ENV_FILE" ]]; then
    bash scripts/dev-env-setup.sh --generate-env-only
  fi
  chmod 600 "$ENV_FILE"
  compose up -d app-1 app-2 nginx
}

setup() {
  prepare
  compose exec -T app-1 bash scripts/dev-env-setup.sh --in-container
}

build() {
  compose exec -T app-1 cargo build --manifest-path "$MANIFEST" --locked --release --bin arima-api
}

check() {
  compose exec -T app-1 bash -lc '
    set -Eeuo pipefail
    cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
    RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
  '
}

start_api() {
  local service="$1"
  compose exec -T "$service" bash -lc '
    set -Eeuo pipefail
    cd /workspaces/arima
    binary="$(readlink -f ./rust-api/target/release/arima-api)"
    [[ -n "$binary" ]] || { echo "Unable to resolve the Rust release binary from $(pwd)." >&2; exit 1; }
    pid_file=/tmp/arima-api.pid

    # Replace only the process previously started by this runner. If the PID
    # file is absent, preserve a manually managed healthy process.
    if [[ -f "$pid_file" ]]; then
      old_pid="$(cat "$pid_file")"
      if [[ "$old_pid" =~ ^[0-9]+$ && -e "/proc/$old_pid/exe" ]]; then
        old_binary="$(readlink "/proc/$old_pid/exe" 2>/dev/null || true)"
        old_binary="${old_binary% (deleted)}"
        if [[ "$old_binary" == "$binary" ]]; then
          kill -TERM "$old_pid" 2>/dev/null || true
          for attempt in $(seq 1 20); do
            kill -0 "$old_pid" 2>/dev/null || break
            sleep 0.25
          done
          if kill -0 "$old_pid" 2>/dev/null; then
            kill -KILL "$old_pid" 2>/dev/null || true
          fi
        fi
      fi
      rm -f "$pid_file"
    elif python3 -c "from urllib.request import urlopen; urlopen(\"http://127.0.0.1:8000/health/ready\", timeout=1)" >/dev/null 2>&1; then
      exit 0
    fi

    [[ -x "$binary" ]] || { echo "Release binary is missing: $binary" >&2; exit 1; }
    nohup "$binary" >/tmp/arima-api.log 2>&1 </dev/null &
    api_pid=$!
    printf "%s\n" "$api_pid" > "$pid_file"

    for attempt in $(seq 1 30); do
      if ! kill -0 "$api_pid" 2>/dev/null; then
        cat /tmp/arima-api.log >&2 || true
        exit 1
      fi
      if python3 -c "from urllib.request import urlopen; urlopen(\"http://127.0.0.1:8000/health/ready\", timeout=1)" >/dev/null 2>&1; then
        exit 0
      fi
      sleep 1
    done
    cat /tmp/arima-api.log >&2 || true
    exit 1
  '
}

start_instances() {
  start_api app-1
  start_api app-2
  compose exec -T nginx wget -qO- http://127.0.0.1:8080/health/ready >/dev/null ||
    die "Nginx could not reach a PostgreSQL-ready Rust API instance."
}

up() {
  setup
  build
  start_instances
  printf 'ARIMA Rust API is running: http://localhost:8080/app/\n'
  printf 'Direct app-1 API: http://localhost:8000/\n'
  printf 'Readiness: http://localhost:8080/health/ready\n'
}

ensure_env() {
  if [[ ! -f "$ENV_FILE" ]]; then
    bash scripts/dev-env-setup.sh --generate-env-only
  fi
  chmod 600 "$ENV_FILE"
}

redis_container_id() {
  local containers id service
  containers="$(compose ps -q)" || return 1
  while read -r id; do
    [[ -n "$id" ]] || continue
    service="$("$RUNTIME" inspect --format '{{index .Config.Labels "com.docker.compose.service"}}' "$id" 2>/dev/null || true)"
    if [[ "$service" == "redis" ]]; then
      printf '%s\n' "$id"
      return 0
    fi
  done <<< "$containers"
}

redis_up() {
  ensure_env
  compose up -d --no-deps redis
  resolve_runtime
  local container_id
  container_id="$(redis_container_id)"
  [[ -n "$container_id" ]] || die "Redis cache container was not created."
  for attempt in $(seq 1 30); do
    local status
    status="$("$RUNTIME" inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$container_id" 2>/dev/null || true)"
    if [[ "$status" == "healthy" ]]; then
      local host_binding
      host_binding="$("$RUNTIME" port "$container_id" 6379/tcp 2>/dev/null | sed -n '1p' || true)"
      printf 'Redis cache is running on %s (non-persistent, profile redis).\n' "${host_binding:-127.0.0.1:6379}"
      return 0
    fi
    if [[ "$status" == "exited" || "$status" == "dead" || -z "$status" ]]; then
      compose logs --tail=100 redis >&2 || true
      die "Redis cache container stopped before becoming healthy (status: ${status:-missing})."
    fi
    sleep 1
  done
  compose logs --tail=100 redis >&2 || true
  die "Redis cache container did not become healthy."
}

redis_check() {
  resolve_runtime
  local container_id
  container_id="$(redis_container_id)"
  [[ -n "$container_id" ]] || die "Redis cache is not running; run 'scripts/arima-rust.sh redis-up' first."
  REDIS_CONTAINER_RUNTIME="$RUNTIME" \
    REDIS_CONTAINER_ID="$container_id" \
    REDIS_EXPECT_SINGLE_DB=1 \
    REDIS_EXPECT_LAZY_EVICTION=1 \
    REDIS_EXPECT_PERFORMANCE=1 \
    REDIS_EXPECT_HARDENED_COMMANDS=1 \
    REDIS_EXPECT_DIR=/data \
    REDIS_EXPECT_MAXCLIENTS=256 \
    bash scripts/qualification/redis-cache-qualification.sh
}

redis_down() {
  resolve_runtime
  local container_id
  container_id="$(redis_container_id)"
  if [[ -z "$container_id" ]]; then
    printf 'Redis cache is not running.\n'
    return 0
  fi
  "$RUNTIME" stop --time 10 "$container_id" >/dev/null
  "$RUNTIME" rm --force "$container_id" >/dev/null
  printf 'Redis cache container removed.\n'
}

start() {
  prepare
  start_instances
  printf 'ARIMA Rust API is running: http://localhost:8080/app/\n'
  printf 'Direct app-1 API: http://localhost:8000/\n'
  printf 'Readiness: http://localhost:8080/health/ready\n'
}

case "${1:-}" in
  setup) setup ;;
  build) build ;;
  check) check ;;
  run)
    compose exec app-1 cargo run --manifest-path "$MANIFEST" --locked --bin arima-api
    ;;
  start) start ;;
  up) up ;;
  logs)
    compose exec -T app-1 tail -n 200 -F /tmp/arima-api.log &
    compose exec -T app-2 tail -n 200 -F /tmp/arima-api.log &
    compose logs -f nginx &
    wait
    ;;
  down) compose stop app-1 app-2 nginx ;;
  redis-up) redis_up ;;
  redis-check) redis_check ;;
  redis-down) redis_down ;;
  -h|--help|help|"") usage ;;
  *) usage >&2; die "unknown command: $1" ;;
esac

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

Commands:
  setup   Prepare local credentials, PostgreSQL roles, migrations and checks
  build   Build the Rust API release binary in app-1
  check   Run Rust fmt, Clippy and PostgreSQL-backed tests
  run     Run one foreground Rust API process in app-1
  start   Start/restart both built API instances behind Nginx
  up      Setup, build and start both Rust API instances behind Nginx
  logs    Follow API and Nginx logs
  down    Stop API and Nginx containers; preserve the PostgreSQL volume
EOF
}

die() { printf 'error: %s\n' "$*" >&2; exit 1; }

command -v docker >/dev/null 2>&1 || die "Docker Engine with Compose v2 is required."
docker compose version >/dev/null 2>&1 || die "Docker Compose v2 is required."

compose() {
  [[ -f "$ENV_FILE" ]] || die "Missing $ENV_FILE; run the setup command first."
  local -a project_args=()
  if [[ -n "${ARIMA_COMPOSE_PROJECT_NAME:-}" ]]; then
    project_args+=(--project-name "$ARIMA_COMPOSE_PROJECT_NAME")
  fi
  docker compose "${project_args[@]}" --env-file "$ENV_FILE" --file "$COMPOSE_FILE" "$@"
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

start() {
  prepare
  build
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
  -h|--help|help|"") usage ;;
  *) usage >&2; die "unknown command: $1" ;;
esac

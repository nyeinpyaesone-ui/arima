#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ENV_FILE="$ROOT_DIR/.devcontainer/.env"
COMPOSE_FILE="$ROOT_DIR/.devcontainer/compose.yaml"
MANIFEST="rust-api/Cargo.toml"
BINARY="rust-api/target/release/arima-api"

usage() {
  cat <<'EOF'
Usage: scripts/arima-rust.sh <command>

Commands:
  setup   Prepare local credentials, PostgreSQL roles, migrations and checks
  build   Build the Rust API release binary in app-1
  check   Run Rust fmt, Clippy and PostgreSQL-backed tests
  run     Run one foreground Rust API process in app-1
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
  docker compose --env-file "$ENV_FILE" --file "$COMPOSE_FILE" "$@"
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
    if python3 -c "from urllib.request import urlopen; urlopen(\"http://127.0.0.1:8000/health/live\", timeout=1)" >/dev/null 2>&1; then
      exit 0
    fi
    nohup ./rust-api/target/release/arima-api >/tmp/arima-api.log 2>&1 </dev/null &
    for attempt in $(seq 1 30); do
      if python3 -c "from urllib.request import urlopen; urlopen(\"http://127.0.0.1:8000/health/live\", timeout=1)" >/dev/null 2>&1; then
        exit 0
      fi
      sleep 1
    done
    cat /tmp/arima-api.log >&2 || true
    exit 1
  '
}

up() {
  setup
  build
  start_api app-1
  start_api app-2
  compose exec -T nginx wget -qO- http://127.0.0.1:8080/health/live >/dev/null ||
    die "Nginx could not reach a healthy Rust API instance."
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
  up) up ;;
  logs) compose logs -f app-1 app-2 nginx ;;
  down) compose stop app-1 app-2 nginx ;;
  -h|--help|help|"") usage ;;
  *) usage >&2; die "unknown command: $1" ;;
esac

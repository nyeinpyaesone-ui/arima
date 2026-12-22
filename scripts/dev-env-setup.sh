#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
ENV_FILE="$ROOT_DIR/.devcontainer/.env"
LEGACY_ENV_FILE="$ROOT_DIR/.env"
REQUESTED_DB_HOST_PORT="${ARIMA_DB_HOST_PORT:-}"
mkdir -p "$ROOT_DIR/.devcontainer"

SKIP_RUST_CHECKS=0
GENERATE_ENV_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --in-container) export ARIMA_DEVCONTAINER=1 ;;
    --skip-rust-checks) SKIP_RUST_CHECKS=1 ;;
    --generate-env-only) GENERATE_ENV_ONLY=1 ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

if [[ "$GENERATE_ENV_ONLY" -eq 1 && "${ARIMA_DEVCONTAINER:-0}" == "1" ]]; then
  echo "--generate-env-only must run on the host before the Dev Container starts." >&2
  exit 2
fi

if [[ "${ARIMA_DEVCONTAINER:-0}" != "1" ]]; then
  if [[ ! -f "$ENV_FILE" ]]; then
    if [[ -f "$LEGACY_ENV_FILE" ]]; then
      cp -- "$LEGACY_ENV_FILE" "$ENV_FILE"
      chmod 600 "$ENV_FILE"
      echo "Migrated existing local credentials from .env to .devcontainer/.env."
    elif command -v docker >/dev/null && docker volume ls --quiet --filter label=com.docker.compose.volume=arima-postgres-data | grep -q .; then
      echo "An existing ARIMA PostgreSQL volume was found but its credentials file is missing. Restore the original .env or .devcontainer/.env; refusing to generate credentials that cannot authenticate to the existing database." >&2
      exit 1
    else
      command -v python3 >/dev/null || { echo "python3 is required to generate local credentials." >&2; exit 1; }
    umask 077
    python3 - <<'PY'
from pathlib import Path
import secrets

admin = secrets.token_hex(24)
runtime = secrets.token_hex(24)
migrator = secrets.token_hex(24)
outbox = secrets.token_hex(24)
ai_password = secrets.token_hex(24)
ai_read_password = secrets.token_hex(24)
host_port = __import__("os").environ.get("ARIMA_DB_HOST_PORT", "5432")
if not host_port.isascii() or not host_port.isdigit() or not 1 <= int(host_port) <= 65535:
    raise SystemExit("ARIMA_DB_HOST_PORT must be an integer between 1 and 65535.")
content = f"""ARIMA_DB_NAME=arima_dev
ARIMA_DB_HOST_PORT={host_port}
ARIMA_DB_ADMIN_USER=arima_admin
ARIMA_DB_ADMIN_PASSWORD={admin}
ARIMA_DB_RUNTIME_USER=arima_runtime
ARIMA_DB_RUNTIME_PASSWORD={runtime}
ARIMA_DB_MIGRATOR_USER=arima_migrator
ARIMA_DB_MIGRATOR_PASSWORD={migrator}
ARIMA_DB_OUTBOX_PASSWORD={outbox}
ARIMA_DB_ADMIN_URL=postgresql://arima_admin:{admin}@127.0.0.1:{host_port}/arima_dev
DATABASE_URL=postgresql+asyncpg://arima_runtime:{runtime}@127.0.0.1:{host_port}/arima_dev
RUST_DATABASE_URL=postgres://arima_runtime:{runtime}@127.0.0.1:{host_port}/arima_dev
MIGRATION_DATABASE_URL=postgresql+psycopg://arima_migrator:{migrator}@127.0.0.1:{host_port}/arima_dev
ARIMA_OUTBOX_DATABASE_URL=postgres://arima_outbox_worker:{outbox}@127.0.0.1:{host_port}/arima_dev
ARIMA_DB_AI_USER=arima_ai
ARIMA_DB_AI_PASSWORD={ai_password}
ARIMA_DB_AI_URL=postgres://arima_ai:{ai_password}@127.0.0.1:{host_port}/arima_dev
ARIMA_DB_AI_READ_USER=arima_ai_read
ARIMA_DB_AI_READ_PASSWORD={ai_read_password}
ARIMA_DB_AI_READ_URL=postgres://arima_ai_read:{ai_read_password}@127.0.0.1:{host_port}/arima_dev
ARIMA_OIDC_ISSUER=
ARIMA_OIDC_AUDIENCE=
ARIMA_OIDC_TENANT_CLAIM=tenant_id
ARIMA_LLM_PROVIDER=ollama
ARIMA_LLM_BASE_URL=http://host.docker.internal:11434/v1
ARIMA_LLM_MODEL=gemma2:2b
ARIMA_LLM_TIMEOUT_SECS=30
PORT=8000
RUST_LOG=info
"""
Path(".devcontainer/.env").write_text(content, encoding="utf-8")
Path(".devcontainer/.env").chmod(0o600)
PY
    echo "Created .devcontainer/.env with unique local-only database passwords."
    fi
  fi

  if ! grep -q '^ARIMA_DB_OUTBOX_PASSWORD=' "$ENV_FILE"; then
    command -v python3 >/dev/null || { echo "python3 is required to add the outbox worker credential." >&2; exit 1; }
    printf '\nARIMA_DB_OUTBOX_PASSWORD=%s\n' "$(python3 -c 'import secrets; print(secrets.token_hex(24))')" >> "$ENV_FILE"
    echo "Added a dedicated local outbox worker credential without changing existing database passwords."
  fi
  chmod 600 "$ENV_FILE"
  # Parse only simple KEY=value entries; do not execute the .env file as shell code.
  while IFS='=' read -r key value; do
    [[ "$key" =~ ^[A-Z][A-Z0-9_]*$ ]] || continue
    export "$key=$value"
  done < "$ENV_FILE"
  if [[ -n "$REQUESTED_DB_HOST_PORT" ]]; then
    ARIMA_DB_HOST_PORT="$REQUESTED_DB_HOST_PORT"
  fi
else
  : "${ARIMA_DB_ADMIN_URL:?Dev Container must provide ARIMA_DB_ADMIN_URL}"
  : "${ARIMA_DB_ADMIN_PASSWORD:?ARIMA_DB_ADMIN_PASSWORD is required}"
  : "${MIGRATION_DATABASE_URL:?MIGRATION_DATABASE_URL is required}"
  : "${RUST_DATABASE_URL:?RUST_DATABASE_URL is required}"
fi

: "${ARIMA_DB_NAME:?ARIMA_DB_NAME is required}"
: "${ARIMA_DB_ADMIN_USER:?ARIMA_DB_ADMIN_USER is required}"
: "${ARIMA_DB_ADMIN_PASSWORD:?ARIMA_DB_ADMIN_PASSWORD is required}"
: "${ARIMA_DB_RUNTIME_USER:?ARIMA_DB_RUNTIME_USER is required}"
: "${ARIMA_DB_RUNTIME_PASSWORD:?ARIMA_DB_RUNTIME_PASSWORD is required}"
: "${ARIMA_DB_MIGRATOR_USER:?ARIMA_DB_MIGRATOR_USER is required}"
: "${ARIMA_DB_MIGRATOR_PASSWORD:?ARIMA_DB_MIGRATOR_PASSWORD is required}"
: "${ARIMA_DB_OUTBOX_PASSWORD:?ARIMA_DB_OUTBOX_PASSWORD is required}"
: "${ARIMA_DB_AI_USER:=arima_ai}"
: "${ARIMA_DB_AI_PASSWORD:=}"
: "${ARIMA_DB_AI_READ_USER:=arima_ai_read}"
: "${ARIMA_DB_AI_READ_PASSWORD:=}"
: "${ARIMA_DB_HOST_PORT:=5432}"
if [[ ! "$ARIMA_DB_HOST_PORT" =~ ^[0-9]+$ ]] || (( ARIMA_DB_HOST_PORT < 1 || ARIMA_DB_HOST_PORT > 65535 )); then
  echo "ARIMA_DB_HOST_PORT must be an integer between 1 and 65535." >&2
  exit 2
fi

if [[ "${ARIMA_DEVCONTAINER:-0}" != "1" ]]; then
  ARIMA_DB_ADMIN_URL="postgresql://${ARIMA_DB_ADMIN_USER}:${ARIMA_DB_ADMIN_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
  DATABASE_URL="postgresql+asyncpg://${ARIMA_DB_RUNTIME_USER}:${ARIMA_DB_RUNTIME_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
  RUST_DATABASE_URL="postgres://${ARIMA_DB_RUNTIME_USER}:${ARIMA_DB_RUNTIME_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
  MIGRATION_DATABASE_URL="postgresql+psycopg://${ARIMA_DB_MIGRATOR_USER}:${ARIMA_DB_MIGRATOR_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
  ARIMA_OUTBOX_DATABASE_URL="postgres://${ARIMA_DB_OUTBOX_USER:-arima_outbox_worker}:${ARIMA_DB_OUTBOX_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
  if [[ -n "${ARIMA_DB_AI_PASSWORD:-}" ]]; then
    ARIMA_DB_AI_URL="postgres://${ARIMA_DB_AI_USER}:${ARIMA_DB_AI_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
    export ARIMA_DB_HOST_PORT ARIMA_DB_ADMIN_URL DATABASE_URL RUST_DATABASE_URL MIGRATION_DATABASE_URL ARIMA_OUTBOX_DATABASE_URL ARIMA_DB_AI_URL
  else
    export ARIMA_DB_HOST_PORT ARIMA_DB_ADMIN_URL DATABASE_URL RUST_DATABASE_URL MIGRATION_DATABASE_URL ARIMA_OUTBOX_DATABASE_URL
  fi
  if [[ -n "${ARIMA_DB_AI_READ_PASSWORD:-}" ]]; then
    ARIMA_DB_AI_READ_URL="postgres://${ARIMA_DB_AI_READ_USER}:${ARIMA_DB_AI_READ_PASSWORD}@127.0.0.1:${ARIMA_DB_HOST_PORT}/${ARIMA_DB_NAME}"
    export ARIMA_DB_AI_READ_URL
  fi
  : "${ARIMA_OUTBOX_DATABASE_URL:?ARIMA_OUTBOX_DATABASE_URL is required}"
  if [[ -n "${ARIMA_DB_AI_PASSWORD:-}" ]]; then
    : "${ARIMA_DB_AI_URL:?ARIMA_DB_AI_URL is required}"
  fi
fi

for credential in ARIMA_DB_ADMIN_PASSWORD ARIMA_DB_RUNTIME_PASSWORD ARIMA_DB_MIGRATOR_PASSWORD ARIMA_DB_OUTBOX_PASSWORD; do
  value="${!credential:-}"
  if [[ "${#value}" -lt 32 || ! "$value" =~ ^[A-Za-z0-9._~-]+$ || "$value" == "GENERATED_BY_SETUP_SCRIPT" || "$value" == "local_admin_only" || "$value" == "local_runtime_only" || "$value" == "local_migrator_only" ]]; then
    echo "$credential must be at least 32 URI-safe characters; update .devcontainer/.env and reopen the container." >&2
    exit 1
  fi
done

if [[ -n "${ARIMA_DB_AI_PASSWORD:-}" ]]; then
  value="${ARIMA_DB_AI_PASSWORD}"
  if [[ "${#value}" -lt 32 || ! "$value" =~ ^[A-Za-z0-9._~-]+$ ]]; then
    echo "ARIMA_DB_AI_PASSWORD must be at least 32 URI-safe characters." >&2
    exit 1
  fi
fi

if [[ "$GENERATE_ENV_ONLY" -eq 1 ]]; then
  echo "Dev Container credentials prepared; no services were started."
  exit 0
fi

if [[ "${ARIMA_DEVCONTAINER:-0}" != "1" ]]; then
  command -v docker >/dev/null || { echo "Docker Engine is required. Start Docker/Podman with Compose v2." >&2; exit 1; }
  docker compose version >/dev/null
  docker compose --env-file "$ENV_FILE" --file .devcontainer/compose.yaml up -d db
fi

if [[ "${ARIMA_DEVCONTAINER:-0}" == "1" ]]; then
  for attempt in $(seq 1 40); do
    if pg_isready -h db -p 5432 -U "$ARIMA_DB_ADMIN_USER" -d "$ARIMA_DB_NAME" >/dev/null 2>&1; then
      break
    fi
    [[ "$attempt" -lt 40 ]] || { echo "PostgreSQL did not become ready at db:5432." >&2; exit 1; }
    sleep 2
  done
  run_admin_sql() {
    PGPASSWORD="$ARIMA_DB_ADMIN_PASSWORD" psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 \
      --set ai_user="$ARIMA_DB_AI_USER" --set ai_password="$ARIMA_DB_AI_PASSWORD" \
      --set ai_read_user="$ARIMA_DB_AI_READ_USER" --set ai_read_password="$ARIMA_DB_AI_READ_PASSWORD" \
      -c "SET arima.ai_user = '$ARIMA_DB_AI_USER'; SET arima.ai_read_user = '$ARIMA_DB_AI_READ_USER'; SET arima.runtime_user = '$ARIMA_DB_RUNTIME_USER'; SET arima.migrator_user = '$ARIMA_DB_MIGRATOR_USER';" \
      -f "$1"
  }
else
  for attempt in $(seq 1 40); do
    if docker compose --env-file "$ENV_FILE" --file .devcontainer/compose.yaml exec -T db pg_isready -U "$ARIMA_DB_ADMIN_USER" -d "$ARIMA_DB_NAME" >/dev/null 2>&1; then
      break
    fi
    [[ "$attempt" -lt 40 ]] || { echo "PostgreSQL did not become ready." >&2; exit 1; }
    sleep 2
  done
  run_admin_sql() {
    docker compose --env-file "$ENV_FILE" --file .devcontainer/compose.yaml exec -T db sh -lc \
      'PGPASSWORD="$POSTGRES_PASSWORD" psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1 --set ai_user="$ARIMA_DB_AI_USER" --set ai_password="$ARIMA_DB_AI_PASSWORD" --set ai_read_user="$ARIMA_DB_AI_READ_USER" --set ai_read_password="$ARIMA_DB_AI_READ_PASSWORD" -c "SET arima.ai_user = '\''$ARIMA_DB_AI_USER'\''; SET arima.ai_read_user = '\''$ARIMA_DB_AI_READ_USER'\''; SET arima.runtime_user = '\''$ARIMA_DB_RUNTIME_USER'\''; SET arima.migrator_user = '\''$ARIMA_DB_MIGRATOR_USER'\'';" -f -' < "$1"
  }
fi

echo "Provisioning separate NOBYPASSRLS runtime and migration roles..."
run_admin_sql scripts/db/bootstrap-roles.sql

command -v python3 >/dev/null || { echo "python3 is required for Alembic and parity tests." >&2; exit 1; }
if [[ ! -x .venv/bin/python ]]; then
  python3 -m venv .venv
  .venv/bin/python -m pip install --disable-pip-version-check --no-input --upgrade pip
fi
# Avoid version-check traffic on every bootstrap; pip still installs only missing
# or changed requirements from the repository requirements file.
export PIP_DISABLE_PIP_VERSION_CHECK=1
export PIP_NO_INPUT=1
.venv/bin/python -m pip install --disable-pip-version-check --no-input -r requirements.txt ruff pytest

echo "Applying the existing Alembic migration lineage..."
MIGRATION_DATABASE_URL="$MIGRATION_DATABASE_URL" .venv/bin/alembic upgrade head

echo "Applying least-privilege runtime grants..."
run_admin_sql scripts/db/grant-runtime-privileges.sql
run_admin_sql scripts/db/verify-runtime-security.sql

echo "Running Python parity checks with the isolated local database administrator..."
DATABASE_URL="$ARIMA_DB_ADMIN_URL" PGPASSWORD="$ARIMA_DB_ADMIN_PASSWORD" .venv/bin/ruff check app migrations tests
DATABASE_URL="$ARIMA_DB_ADMIN_URL" PGPASSWORD="$ARIMA_DB_ADMIN_PASSWORD" .venv/bin/pytest
run_admin_sql scripts/db/verify-runtime-security.sql

if [[ "$SKIP_RUST_CHECKS" -eq 0 ]]; then
  command -v cargo >/dev/null || { echo "Rust stable toolchain is required. Use the Dev Container Rust feature or install rustup." >&2; exit 1; }
  echo "Running Rust formatting, Clippy, and PostgreSQL readiness tests as $ARIMA_DB_RUNTIME_USER..."
  cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check
  RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings
  RUST_DATABASE_URL="$RUST_DATABASE_URL" cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features
fi

echo "ARIMA development bootstrap and configured checks completed."
echo "Local API port: ${PORT:-8000}; PostgreSQL: ${ARIMA_DB_NAME}."
echo "OIDC protected endpoints require ARIMA_OIDC_ISSUER and ARIMA_OIDC_AUDIENCE."

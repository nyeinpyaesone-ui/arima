#!/usr/bin/env bash
# dev-env-rebase.sh — Rebase local dev environment after upstream changes
#
# Usage: bash scripts/dev-env-rebase.sh [--dry-run]
#
# This script helps when you've pulled upstream changes that may have:
# - New required environment variables
# - Changed database schema (migrations)
# - Updated toolchain versions
# - Modified compose services
#
# It preserves your local database data while updating configuration.

set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ENV_FILE="$ROOT_DIR/.devcontainer/.env"
COMPOSE_FILE="$ROOT_DIR/.devcontainer/compose.yaml"
DRY_RUN=0

for arg in "$@"; do
    case "$arg" in
        --dry-run) DRY_RUN=1 ;;
        *) echo "Unknown argument: $arg" >&2; exit 2 ;;
    esac
done

if [[ ! -f "$ENV_FILE" ]]; then
    echo "No existing .devcontainer/.env found. Run 'bash scripts/dev-env-setup.sh --generate-env-only' first." >&2
    exit 1
fi

echo "=== Dev Environment Rebase ==="
echo "Root: $ROOT_DIR"
echo "Env file: $ENV_FILE"
echo "Compose file: $COMPOSE_FILE"
[[ $DRY_RUN -eq 1 ]] && echo "DRY RUN MODE - no changes will be applied"

# 1. Backup current env
BACKUP_FILE="${ENV_FILE}.pre-rebase.$(date +%Y%m%d-%H%M%S)"
if [[ $DRY_RUN -eq 0 ]]; then
    cp "$ENV_FILE" "$BACKUP_FILE"
    echo "Backed up current env to: $BACKUP_FILE"
else
    echo "[dry-run] Would backup current env to: $BACKUP_FILE"
fi

# 2. Generate a fresh env template to compare
TEMP_ENV="$(mktemp)"
cat > "$TEMP_ENV" <<'PY'
import secrets
import os

host_port = os.environ.get("ARIMA_DB_HOST_PORT", "5432")
admin = secrets.token_hex(24)
runtime = secrets.token_hex(24)
migrator = secrets.token_hex(24)
outbox = secrets.token_hex(24)
ai_password = secrets.token_hex(24)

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
ARIMA_DB_AI_URL=postgres://arima_ai:{ai_password}@db:5432/arima_dev
ARIMA_OIDC_ISSUER=
ARIMA_OIDC_AUDIENCE=
ARIMA_OIDC_CLIENT_ID=
ARIMA_OIDC_TENANT_CLAIM=tenant_id
ARIMA_LLM_PROVIDER=ollama
ARIMA_LLM_BASE_URL=http://host.docker.internal:11434/v1
ARIMA_LLM_MODEL=gemma2:2b
ARIMA_LLM_TIMEOUT_SECS=30
PORT=8000
RUST_LOG=info
"""
with open("$TEMP_ENV", "w") as f:
    f.write(content)
PY
python3 -c "$(cat <<'PY'
import secrets
import os

host_port = os.environ.get("ARIMA_DB_HOST_PORT", "5432")
admin = secrets.token_hex(24)
runtime = secrets.token_hex(24)
migrator = secrets.token_hex(24)
outbox = secrets.token_hex(24)
ai_password = secrets.token_hex(24)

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
ARIMA_DB_AI_URL=postgres://arima_ai:{ai_password}@db:5432/arima_dev
ARIMA_OIDC_ISSUER=
ARIMA_OIDC_AUDIENCE=
ARIMA_OIDC_CLIENT_ID=
ARIMA_OIDC_TENANT_CLAIM=tenant_id
ARIMA_LLM_PROVIDER=ollama
ARIMA_LLM_BASE_URL=http://host.docker.internal:11434/v1
ARIMA_LLM_MODEL=gemma2:2b
ARIMA_LLM_TIMEOUT_SECS=30
PORT=8000
RUST_LOG=info
"""
with open("TEMP_ENV_PLACEHOLDER", "w") as f:
    f.write(content)
PY
)"

# Actually run the python to generate template
python3 <<'PY' > "$TEMP_ENV"
import secrets
import os

host_port = os.environ.get("ARIMA_DB_HOST_PORT", "5432")
admin = secrets.token_hex(24)
runtime = secrets.token_hex(24)
migrator = secrets.token_hex(24)
outbox = secrets.token_hex(24)
ai_password = secrets.token_hex(24)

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
ARIMA_DB_AI_URL=postgres://arima_ai:{ai_password}@db:5432/arima_dev
ARIMA_OIDC_ISSUER=
ARIMA_OIDC_AUDIENCE=
ARIMA_OIDC_CLIENT_ID=
ARIMA_OIDC_TENANT_CLAIM=tenant_id
ARIMA_LLM_PROVIDER=ollama
ARIMA_LLM_BASE_URL=http://host.docker.internal:11434/v1
ARIMA_LLM_MODEL=gemma2:2b
ARIMA_LLM_TIMEOUT_SECS=30
PORT=8000
RUST_LOG=info
"""
with open("TEMP_ENV_PLACEHOLDER", "w") as f:
    f.write(content)
PY

# Fix the temp file path
TEMP_ENV_ACTUAL="$(mktemp)"
python3 <<'PY' > "$TEMP_ENV_ACTUAL"
import secrets
import os

host_port = os.environ.get("ARIMA_DB_HOST_PORT", "5432")
admin = secrets.token_hex(24)
runtime = secrets.token_hex(24)
migrator = secrets.token_hex(24)
outbox = secrets.token_hex(24)
ai_password = secrets.token_hex(24)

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
ARIMA_DB_AI_URL=postgres://arima_ai:{ai_password}@db:5432/arima_dev
ARIMA_OIDC_ISSUER=
ARIMA_OIDC_AUDIENCE=
ARIMA_OIDC_CLIENT_ID=
ARIMA_OIDC_TENANT_CLAIM=tenant_id
ARIMA_LLM_PROVIDER=ollama
ARIMA_LLM_BASE_URL=http://host.docker.internal:11434/v1
ARIMA_LLM_MODEL=gemma2:2b
ARIMA_LLM_TIMEOUT_SECS=30
PORT=8000
RUST_LOG=info
"""
with open("/dev/stdout", "w") as f:
    f.write(content)
PY

# 3. Extract keys from current env and template
current_keys=$(grep -E '^[A-Z][A-Z0-9_]*=' "$ENV_FILE" | cut -d= -f1 | sort)
template_keys=$(grep -E '^[A-Z][A-Z0-9_]*=' "$TEMP_ENV_ACTUAL" | cut -d= -f1 | sort)

# 4. Find new keys in template not in current
new_keys=$(comm -13 <(echo "$current_keys") <(echo "$template_keys"))
# Find keys in current not in template (deprecated)
deprecated_keys=$(comm -23 <(echo "$current_keys") <(echo "$template_keys"))

echo
echo "=== Environment Variable Diff ==="
if [[ -n "$new_keys" ]]; then
    echo "NEW keys (in upstream template, not in your env):"
    echo "$new_keys" | sed 's/^/  + /'
else
    echo "No new required environment variables."
fi

if [[ -n "$deprecated_keys" ]]; then
    echo "DEPRECATED keys (in your env, not in upstream template):"
    echo "$deprecated_keys" | sed 's/^/  - /'
else
    echo "No deprecated environment variables."
fi

# 5. Check toolchain versions
echo
echo "=== Toolchain Version Check ==="
if [[ -f "rust-toolchain.toml" ]]; then
    rust_version=$(grep '^channel' rust-toolchain.toml | cut -d'"' -f2)
    echo "rust-toolchain.toml: $rust_version"
fi
if [[ -f ".python-version" ]]; then
    python_version=$(cat .python-version)
    echo ".python-version: $python_version"
fi

# 6. Check for new migrations
echo
echo "=== Migration Check ==="
migration_count=$(ls migrations/versions/*.py 2>/dev/null | wc -l)
echo "Total migrations: $migration_count"
if [[ -f "alembic.ini" ]]; then
    # Would need DB connection to check current head
    echo "Run 'alembic current' inside container to check applied migrations."
fi

# 7. Check compose services
echo
echo "=== Compose Service Check ==="
compose_services=$(grep '^  [a-z-]*:' "$COMPOSE_FILE" | grep -v '^  ' | sed 's/://' | sed 's/^  //')
echo "Services defined in compose.yaml:"
echo "$compose_services" | sed 's/^/  /'

# 8. Summary and recommendations
echo
echo "=== Recommendations ==="
if [[ -n "$new_keys" ]]; then
    echo "1. Add new environment variables to $ENV_FILE (or regenerate with --generate-env-only)"
fi
if [[ -n "$deprecated_keys" ]]; then
    echo "2. Consider removing deprecated variables from $ENV_FILE"
fi
echo "3. Run 'bash scripts/dev-env-setup.sh --generate-env-only' to regenerate with new template (preserves DB if volume exists)"
echo "4. Run 'bash scripts/arima-rust.sh setup' to apply migrations and checks"
echo "5. Run 'bash scripts/arima-rust.sh check' to verify Rust toolchain and tests"

# Cleanup
rm -f "$TEMP_ENV" "$TEMP_ENV_ACTUAL"

echo
echo "=== Rebase Complete ==="
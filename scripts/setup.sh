#!/usr/bin/env bash
# Idempotent local development bootstrap for ARIMA.
set -Eeuo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
VENV_DIR="${REPO_ROOT}/.venv"

log() { printf '[arima-setup] %s\n' "$*"; }
fail() { printf '[arima-setup] ERROR: %s\n' "$*" >&2; exit 1; }

# Prefer the repository's Python 3.12 baseline. PYTHON_BIN may override discovery.
if [[ -n "${PYTHON_BIN:-}" ]]; then
  command -v "$PYTHON_BIN" >/dev/null 2>&1 || fail "PYTHON_BIN='$PYTHON_BIN' was not found."
  BASE_PYTHON="$PYTHON_BIN"
else
  BASE_PYTHON=""
  for candidate in python3.12 python3 python; do
    if command -v "$candidate" >/dev/null 2>&1; then
      BASE_PYTHON="$candidate"
      break
    fi
  done
fi
[[ -n "$BASE_PYTHON" ]] || fail "Python 3.12+ is required. Install Python 3.12 or set PYTHON_BIN."

"$BASE_PYTHON" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 12) else 1)' \
  || fail "Found $("$BASE_PYTHON" --version), but ARIMA requires Python 3.12 or newer."

cd "$REPO_ROOT"
if [[ ! -d "$VENV_DIR" ]]; then
  log "Creating isolated virtual environment at .venv"
  "$BASE_PYTHON" -m venv "$VENV_DIR"
else
  log "Reusing existing .venv"
fi

VENV_PYTHON="${VENV_DIR}/bin/python"
[[ -x "$VENV_PYTHON" ]] || fail ".venv exists but its Python executable is missing; inspect it before replacing it."

log "Installing development dependencies"
"$VENV_PYTHON" -m pip install --disable-pip-version-check -r requirements-dev.txt

log "Validating application imports"
"$VENV_PYTHON" -c 'from app.main import app; import fastapi, httpx, pytest; print(f"ARIMA setup OK — FastAPI {fastapi.__version__}")'

log "Running the existing test suite"
"$VENV_PYTHON" -m pytest

log "Setup completed. Activate with: source .venv/bin/activate"
log "Start the API with: uvicorn app.main:app --reload"

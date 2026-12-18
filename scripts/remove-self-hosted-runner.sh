#!/usr/bin/env bash
set -euo pipefail

# Remove/unregister a GitHub Actions self-hosted runner for arima.
# Requires a short-lived removal token from GitHub runner settings.
#
# Usage:
#   RUNNER_TOKEN=<removal-token> ./scripts/remove-self-hosted-runner.sh
# Optional:
#   RUNNER_DIR=$HOME/actions-runner-arima
#   STOP_SERVICE=1

RUNNER_TOKEN="${RUNNER_TOKEN:-}"
RUNNER_DIR="${RUNNER_DIR:-$HOME/actions-runner-arima}"
STOP_SERVICE="${STOP_SERVICE:-1}"

if [[ -z "$RUNNER_TOKEN" ]]; then
  echo "ERROR: RUNNER_TOKEN (removal token) is required." >&2
  exit 1
fi

if [[ ! -d "$RUNNER_DIR" ]]; then
  echo "Runner directory not found: $RUNNER_DIR" >&2
  exit 1
fi

cd "$RUNNER_DIR"

if [[ "$STOP_SERVICE" == "1" && -x ./svc.sh ]]; then
  if sudo ./svc.sh status >/dev/null 2>&1; then
    sudo ./svc.sh stop || true
    sudo ./svc.sh uninstall || true
  fi
fi

./config.sh remove --token "$RUNNER_TOKEN"
echo "Runner removed from GitHub registration."

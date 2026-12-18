#!/usr/bin/env bash
set -euo pipefail

# Bootstrap a GitHub Actions self-hosted runner for the arima repository.
# This script is intentionally explicit and safe-by-default: it does not install
# a service unless requested, and it requires a short-lived registration token.
#
# Usage:
#   RUNNER_URL=https://github.com/<owner>/arima \
#   RUNNER_TOKEN=<registration-token> \
#   RUNNER_LABELS=self-hosted,linux,x64,arima \
#   ./scripts/setup-self-hosted-runner.sh
#
# Optional env vars:
#   RUNNER_VERSION=2.325.0
#   RUNNER_NAME=$(hostname)-arima
#   RUNNER_WORKDIR=_work
#   RUNNER_DIR=/opt/actions-runner-arima
#   INSTALL_SERVICE=1            # install and start systemd service (Linux)
#   RUN_AS_USER=actions-runner   # user for service install
#   EPHEMERAL=1                  # register as ephemeral runner
#   DISABLE_AUTO_UPDATE=0

RUNNER_URL="${RUNNER_URL:-}"
RUNNER_TOKEN="${RUNNER_TOKEN:-}"
RUNNER_VERSION="${RUNNER_VERSION:-2.325.0}"
RUNNER_NAME="${RUNNER_NAME:-$(hostname)-arima}"
RUNNER_LABELS="${RUNNER_LABELS:-self-hosted,linux,x64,arima}"
RUNNER_WORKDIR="${RUNNER_WORKDIR:-_work}"
RUNNER_DIR="${RUNNER_DIR:-$HOME/actions-runner-arima}"
INSTALL_SERVICE="${INSTALL_SERVICE:-0}"
RUN_AS_USER="${RUN_AS_USER:-actions-runner}"
EPHEMERAL="${EPHEMERAL:-0}"
DISABLE_AUTO_UPDATE="${DISABLE_AUTO_UPDATE:-0}"

if [[ -z "$RUNNER_URL" || -z "$RUNNER_TOKEN" ]]; then
  echo "ERROR: RUNNER_URL and RUNNER_TOKEN are required." >&2
  echo "Get a short-lived token from: GitHub repo -> Settings -> Actions -> Runners -> New self-hosted runner." >&2
  exit 1
fi

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)   RUNNER_ARCH="linux-x64" ;;
  Linux-aarch64)  RUNNER_ARCH="linux-arm64" ;;
  Darwin-x86_64)  RUNNER_ARCH="osx-x64" ;;
  Darwin-arm64)   RUNNER_ARCH="osx-arm64" ;;
  *)
    echo "Unsupported platform: $(uname -s)-$(uname -m). Adjust RUNNER_ARCH manually." >&2
    exit 1
    ;;
esac

mkdir -p "$RUNNER_DIR"
cd "$RUNNER_DIR"

TARBALL="actions-runner-${RUNNER_ARCH}-${RUNNER_VERSION}.tar.gz"
URL="https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/${TARBALL}"

if [[ ! -f ./config.sh ]]; then
  echo "Downloading GitHub Actions runner ${RUNNER_VERSION} (${RUNNER_ARCH})..."
  curl -fsSL -o "$TARBALL" "$URL"
  tar xzf "$TARBALL"
fi

echo "Configuring runner for $RUNNER_URL"
CONFIG_ARGS=(
  --url "$RUNNER_URL"
  --token "$RUNNER_TOKEN"
  --name "$RUNNER_NAME"
  --labels "$RUNNER_LABELS"
  --work "$RUNNER_WORKDIR"
  --unattended
  --replace
)

if [[ "$EPHEMERAL" == "1" ]]; then
  CONFIG_ARGS+=(--ephemeral)
fi
if [[ "$DISABLE_AUTO_UPDATE" == "1" ]]; then
  CONFIG_ARGS+=(--disableupdate)
fi

./config.sh "${CONFIG_ARGS[@]}"

if [[ "$INSTALL_SERVICE" == "1" ]]; then
  if [[ "$(uname -s)" != "Linux" ]]; then
    echo "Service install is only automated for Linux systemd in this script." >&2
    exit 1
  fi
  echo "Installing systemd service (may require sudo)..."
  sudo ./svc.sh install "$RUN_AS_USER"
  sudo ./svc.sh start
  sudo ./svc.sh status || true
  echo "Runner service installed. Logs: journalctl -u actions.runner.* -f"
else
  echo "Runner configured. Start it interactively with:"
  echo "  cd '$RUNNER_DIR' && ./run.sh"
  echo "Or install as a service on Linux with:"
  echo "  sudo ./svc.sh install $RUN_AS_USER && sudo ./svc.sh start"
fi

cat <<'NOTE'

Security notes (important for self-hosted runners):
- Use self-hosted runners only for trusted repositories/workflows. Avoid using them for public repos or untrusted pull_request code.
- Prefer ephemeral runners for untrusted workloads.
- Run the runner as a low-privilege user; do not run as root.
- Keep OS, runner, Docker, and toolchains patched.
- Restrict network egress and repository/environment secrets to least privilege.
- Use GitHub environments with required reviewers for sensitive jobs.
NOTE

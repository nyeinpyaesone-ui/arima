#!/usr/bin/env bash
set -euo pipefail
umask 027

# Bootstrap a GitHub Actions self-hosted runner for the arima repository.
# The tarball is checksum-verified before extraction; pinned digests come from
# the actions/runner release assets. No service is installed unless requested.
#
# Usage:
#   RUNNER_URL=https://github.com/<owner>/arima \
#   RUNNER_TOKEN=<registration-token> \
#   ./scripts/setup-self-hosted-runner.sh
#
# Optional env vars:
#   RUNNER_VERSION=2.325.0
#   RUNNER_SHA256=<64-char lowercase hex>  # required for versions without a pin
#   RUNNER_NAME=$(hostname)-arima
#   RUNNER_LABELS=<derived unless set; must include self-hosted,<os>,<arch>,arima>
#   RUNNER_WORKDIR=_work
#   RUNNER_DIR=/path/to/actions-runner-arima
#   INSTALL_SERVICE=1            # install and start systemd service (Linux)
#   RUN_AS_USER=actions-runner   # user for service install
#   EPHEMERAL=0                  # opt out of ephemeral registration (discouraged on public repos)
#   DISABLE_AUTO_UPDATE=0

RUNNER_URL="${RUNNER_URL:-}"
RUNNER_TOKEN="${RUNNER_TOKEN:-}"
RUNNER_VERSION="${RUNNER_VERSION:-2.325.0}"
RUNNER_SHA256="${RUNNER_SHA256:-}"
RUNNER_NAME="${RUNNER_NAME:-$(hostname)-arima}"
RUNNER_LABELS="${RUNNER_LABELS:-}"
RUNNER_WORKDIR="${RUNNER_WORKDIR:-_work}"
: "${HOME:?HOME must be set, or set RUNNER_DIR explicitly}"
RUNNER_DIR="${RUNNER_DIR:-$HOME/actions-runner-arima}"
INSTALL_SERVICE="${INSTALL_SERVICE:-0}"
RUN_AS_USER="${RUN_AS_USER:-actions-runner}"
EPHEMERAL="${EPHEMERAL:-1}"
DISABLE_AUTO_UPDATE="${DISABLE_AUTO_UPDATE:-0}"

if [[ -z "$RUNNER_URL" || -z "$RUNNER_TOKEN" ]]; then
  echo "ERROR: RUNNER_URL and RUNNER_TOKEN are required." >&2
  echo "Get a short-lived token from: GitHub repo -> Settings -> Actions -> Runners -> New self-hosted runner." >&2
  exit 1
fi
if [[ "$RUNNER_URL" != https://* ]]; then
  echo "ERROR: RUNNER_URL must use HTTPS so the registration token is not sent in cleartext." >&2
  exit 1
fi
if [[ ! "$RUNNER_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "ERROR: RUNNER_VERSION must be a numeric x.y.z release version." >&2
  exit 1
fi

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)   RUNNER_ARCH="linux-x64" ;;
  Linux-aarch64)  RUNNER_ARCH="linux-arm64" ;;
  Darwin-x86_64)  RUNNER_ARCH="osx-x64" ;;
  Darwin-arm64)   RUNNER_ARCH="osx-arm64" ;;
  *)
    echo "Unsupported platform: $(uname -s)-$(uname -m). Set RUNNER_SHA256 and extend the arch case manually." >&2
    exit 1
    ;;
esac
case "$RUNNER_ARCH" in
  linux-x64)   DERIVED_OS="linux"; DERIVED_ARCH="x64" ;;
  linux-arm64) DERIVED_OS="linux"; DERIVED_ARCH="arm64" ;;
  osx-x64)     DERIVED_OS="macos"; DERIVED_ARCH="x64" ;;
  osx-arm64)   DERIVED_OS="macos"; DERIVED_ARCH="arm64" ;;
esac
DERIVED_LABELS="self-hosted,${DERIVED_OS},${DERIVED_ARCH},arima"
if [[ -z "$RUNNER_LABELS" ]]; then
  RUNNER_LABELS="$DERIVED_LABELS"
else
  for required_label in self-hosted "$DERIVED_OS" "$DERIVED_ARCH" arima; do
    case ",$RUNNER_LABELS," in
      *,"$required_label",*) ;;
      *)
        echo "WARNING: RUNNER_LABELS=${RUNNER_LABELS} omits ${required_label}; workflows may route to the wrong host." >&2
        ;;
    esac
  done
fi

# Pinned sha256 digests of the v2.325.0 release assets (source: GitHub release API).
if [[ -z "$RUNNER_SHA256" ]]; then
  case "${RUNNER_ARCH}-${RUNNER_VERSION}" in
    linux-x64-2.325.0)
      RUNNER_SHA256="5020da7139d85c776059f351e0de8fdec753affc9c558e892472d43ebeb518f4" ;;
    linux-arm64-2.325.0)
      RUNNER_SHA256="0e916ad0d354089d320011c132d46bdbe3353c8b925a2e1056c7c8e85d2f2490" ;;
    osx-x64-2.325.0)
      RUNNER_SHA256="0562bd934b27ca0c6d8a357df00809fbc7b4d5524d4aeb6ec152e14fd520a4c3" ;;
    osx-arm64-2.325.0)
      RUNNER_SHA256="155cc00c217bdc3a74f1c0534e8e3bde1a2d9e2186f01f68a9dec185628fe749" ;;
    *)
      echo "ERROR: no pinned checksum for ${RUNNER_ARCH}-${RUNNER_VERSION}; set RUNNER_SHA256 to the release asset's sha256." >&2
      exit 1 ;;
  esac
fi
if [[ ! "$RUNNER_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
  echo "ERROR: RUNNER_SHA256 must be 64 lowercase hexadecimal characters." >&2
  exit 1
fi

if [[ "$(id -u)" -eq 0 && "$INSTALL_SERVICE" != "1" ]]; then
  echo "WARNING: configuring the runner as root is discouraged; run as a low-privilege user." >&2
fi

mkdir -p "$RUNNER_DIR"
cd "$RUNNER_DIR"

TARBALL="actions-runner-${RUNNER_ARCH}-${RUNNER_VERSION}.tar.gz"
URL="https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/${TARBALL}"

if [[ ! -f ./config.sh ]]; then
  echo "Downloading GitHub Actions runner ${RUNNER_VERSION} (${RUNNER_ARCH})..."
  curl -fsSL --retry 3 --max-time 300 --proto '=https' --tlsv1.2 -o "$TARBALL" "$URL"

  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL_SHA256="$(sha256sum "$TARBALL" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    ACTUAL_SHA256="$(shasum -a 256 "$TARBALL" | awk '{print $1}')"
  else
    echo "ERROR: sha256sum or shasum is required to verify the runner tarball." >&2
    exit 1
  fi
  if [[ "$ACTUAL_SHA256" != "$RUNNER_SHA256" ]]; then
    echo "ERROR: checksum mismatch for $TARBALL (expected $RUNNER_SHA256, got $ACTUAL_SHA256)." >&2
    rm -f "$TARBALL"
    exit 1
  fi
  echo "Checksum verified."
  tar xzf "$TARBALL"
  rm -f "$TARBALL"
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
else
  echo "WARNING: EPHEMERAL=0 registers a persistent runner; this is discouraged for a public repository." >&2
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
- Use self-hosted runners only for trusted repositories/workflows. Avoid public repos or untrusted pull_request code.
- Ephemeral registration is the default (EPHEMERAL=1); each job must register a fresh runner or JIT config.
- Run the runner as a low-privilege user; do not run as root.
- The runner tarball is verified against a pinned sha256; set RUNNER_SHA256 explicitly when changing versions.
- Keep OS, runner, Docker, and toolchains patched.
- Restrict network egress and repository/environment secrets to least privilege.
- Use GitHub environments with required reviewers for sensitive jobs.
NOTE

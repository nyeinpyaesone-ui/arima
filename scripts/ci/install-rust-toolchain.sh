#!/usr/bin/env bash
# Install the exact Rust toolchain pinned in rust-toolchain.toml.
#
# Workflows must call this script instead of repeating `rustup toolchain
# install <channel>`: the manifest is the single source of truth, so a pin
# bump cannot silently leave CI on an older or newer toolchain. When rustup
# is absent (for example in a fresh GitHub-hosted runner environment), bootstrap
# a checksum-pinned rustup-init so no host-local Rust installation is assumed.
set -Eeuo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
manifest="${repo_root}/rust-toolchain.toml"
if [[ ! -f "$manifest" ]]; then
  echo "missing pinned toolchain manifest: $manifest" >&2
  exit 1
fi

cargo_home="${CARGO_HOME:-${HOME}/.cargo}"
export PATH="${cargo_home}/bin:${PATH}"

if ! command -v rustup >/dev/null 2>&1; then
  rustup_version="1.29.4"
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64)
      rustup_target="x86_64-unknown-linux-gnu"
      rustup_sha256="dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13"
      ;;
    Linux-aarch64)
      rustup_target="aarch64-unknown-linux-gnu"
      rustup_sha256="62688ed6e38d7331725d3d7d6029811188350be85d74f07f6edf22929a8a9125"
      ;;
    *)
      echo "rustup is absent and automatic bootstrap supports only Linux x86_64/aarch64." >&2
      exit 1
      ;;
  esac

  work_dir="$(mktemp -d)"
  cleanup() {
    rm -rf "$work_dir"
  }
  trap cleanup EXIT

  rustup_init="${work_dir}/rustup-init"
  curl --fail --silent --show-error --location --retry 3 --max-time 300 \
    --proto '=https' --tlsv1.2 --output "$rustup_init" \
    "https://static.rust-lang.org/rustup/archive/${rustup_version}/${rustup_target}/rustup-init"
  printf '%s  %s\n' "$rustup_sha256" "$rustup_init" | sha256sum --check --strict
  chmod 0755 "$rustup_init"
  "$rustup_init" --yes --no-modify-path --profile minimal --default-toolchain none
  rm -rf "$work_dir"
  trap - EXIT
  hash -r
  if ! command -v rustup >/dev/null 2>&1; then
    echo "rustup bootstrap completed but rustup is not executable on PATH." >&2
    exit 1
  fi
fi

if [[ -n "${GITHUB_PATH:-}" && -d "${cargo_home}/bin" ]]; then
  if ! grep -Fqx "${cargo_home}/bin" "$GITHUB_PATH" 2>/dev/null; then
    echo "${cargo_home}/bin" >> "$GITHUB_PATH"
  fi
fi

exec python3 - "$manifest" <<'PY'
import shutil
import subprocess
import sys
import tomllib

manifest = sys.argv[1]
with open(manifest, "rb") as handle:
    toolchain = tomllib.load(handle).get("toolchain")

if not isinstance(toolchain, dict):
    raise SystemExit(f"{manifest}: missing [toolchain] table")

channel = str(toolchain.get("channel", "")).strip()
if not channel:
    raise SystemExit(f"{manifest}: toolchain.channel is required")

profile = str(toolchain.get("profile", "default")).strip() or "default"
components = toolchain.get("components", [])
if not isinstance(components, list):
    raise SystemExit(f"{manifest}: toolchain.components must be a list")

if shutil.which("rustup") is None:
    raise SystemExit("rustup is required to install the pinned Rust toolchain")

install = ["rustup", "toolchain", "install", channel, "--profile", profile]
for component in components:
    install += ["--component", str(component)]
subprocess.run(install, check=True)
subprocess.run(["rustup", "default", channel], check=True)

reported = subprocess.run(
    ["rustc", "--version"], check=True, capture_output=True, text=True
).stdout.split()
if len(reported) < 2 or reported[1] != channel:
    raise SystemExit(
        f"rustc reports {reported[1:2] or 'no version'}, expected {channel!r} "
        f"from {manifest}"
    )
print(
    f"Rust toolchain {channel} ({profile}) installed "
    f"with components: {', '.join(map(str, components)) or 'none'}"
)
PY

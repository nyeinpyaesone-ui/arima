#!/usr/bin/env bash
# Install the exact Rust toolchain pinned in rust-toolchain.toml.
#
# Workflows must call this script instead of repeating `rustup toolchain
# install <channel>`: the manifest is the single source of truth, so a pin
# bump cannot silently leave CI on an older or newer toolchain.
set -Eeuo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
manifest="${repo_root}/rust-toolchain.toml"
if [[ ! -f "$manifest" ]]; then
  echo "missing pinned toolchain manifest: $manifest" >&2
  exit 1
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

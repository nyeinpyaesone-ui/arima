#!/usr/bin/env bash
# Install a checksum-verified Trivy release binary for container-image scanning.
#
# Set TRIVY_CACHE_DIR to reuse a cached release archive; restored archives are
# checksum-verified again and corrupt entries are discarded. Never cache
# Trivy's vulnerability database (~/.cache/trivy) so scans see current advisories.
#
# Usage: TRIVY_CACHE_DIR=<dir> bash scripts/ci/install-trivy.sh <install-dir>
set -Eeuo pipefail

install_dir="${1:-${RUNNER_TEMP:-/tmp}/trivy}"
trivy_version="0.77.0"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    asset="trivy_${trivy_version}_Linux-64bit.tar.gz"
    expected_sha256="c9504e6ff8184b91e8e7266c84ad8538f76347f1e5488e07cb083855883cd9a6"
    ;;
  Linux-aarch64)
    asset="trivy_${trivy_version}_Linux-ARM64.tar.gz"
    expected_sha256="fd74c0251b136a68532f1cdbe38c3a52c2da1b4f11b0b81f643babfbc36ca595"
    ;;
  *)
    echo "Unsupported platform for pinned Trivy: $(uname -s)-$(uname -m)" >&2
    exit 1
    ;;
esac

base_url="https://github.com/aquasecurity/trivy/releases/download/v${trivy_version}"
cache_dir="${TRIVY_CACHE_DIR:-}"
work_dir="$(mktemp -d)"
cleanup() {
  rm -rf "$work_dir"
}
trap cleanup EXIT

verify_archive() {
  printf '%s  %s\n' "$expected_sha256" "$1" | sha256sum --check --strict >/dev/null
}

if [[ -n "$cache_dir" ]]; then
  archive_dir="$cache_dir"
else
  archive_dir="$work_dir"
fi
mkdir -p "$archive_dir"
archive="${archive_dir}/${asset}"

# A restored cache is never trusted blindly: verify the pinned archive digest
# and discard a corrupt entry before falling back to a fresh download.
if [[ -f "$archive" ]] && ! verify_archive "$archive"; then
  rm -f "$archive"
fi
if [[ ! -f "$archive" ]]; then
  partial="${archive}.partial.$$"
  curl --fail --silent --show-error --location --retry 3 --max-time 300 \
    --proto '=https' --tlsv1.2 --output "$partial" "${base_url}/${asset}"
  if ! verify_archive "$partial"; then
    rm -f "$partial"
    echo "Trivy archive checksum verification failed for ${asset}." >&2
    exit 1
  fi
  mv "$partial" "$archive"
fi
verify_archive "$archive" || {
  echo "Cached Trivy archive checksum verification failed for ${asset}." >&2
  exit 1
}

mkdir -p "$install_dir"
tar --extract --gzip --file "$archive" --directory "$work_dir" --no-same-owner trivy
install -m 0755 "${work_dir}/trivy" "${install_dir}/trivy"
"${install_dir}/trivy" --version >/dev/null
if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "$install_dir" >> "$GITHUB_PATH"
fi
echo "Installed pinned Trivy ${trivy_version} to ${install_dir}"

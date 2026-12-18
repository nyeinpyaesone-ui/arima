#!/usr/bin/env bash
# Install a checksum-verified Trivy release binary for container-image scanning.
#
# Usage: bash scripts/ci/install-trivy.sh <install-dir>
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
work_dir="$(mktemp -d)"
cleanup() {
  rm -rf "$work_dir"
}
trap cleanup EXIT

archive="${work_dir}/${asset}"
curl --fail --silent --show-error --location --retry 3 --max-time 300 \
  --proto '=https' --tlsv1.2 --output "$archive" "${base_url}/${asset}"
echo "${expected_sha256}  ${archive}" | sha256sum --check --strict

mkdir -p "$install_dir"
tar --extract --gzip --file "$archive" --directory "$work_dir" --no-same-owner trivy
install -m 0755 "${work_dir}/trivy" "${install_dir}/trivy"
"${install_dir}/trivy" --version >/dev/null
if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "$install_dir" >> "$GITHUB_PATH"
fi
echo "Installed pinned Trivy ${trivy_version} to ${install_dir}"

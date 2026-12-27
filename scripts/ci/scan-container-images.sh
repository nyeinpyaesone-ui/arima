#!/usr/bin/env bash
# Scan built or published container images and fail on fixable critical vulnerabilities.
# Advisories with no fixed version are reported by Trivy but ignored by this gate.
#
# Usage: bash scripts/ci/scan-container-images.sh <image> [image...]
set -Eeuo pipefail

command -v trivy >/dev/null 2>&1 || {
  echo "Trivy is required to scan container images." >&2
  exit 1
}
if [[ "$#" -eq 0 ]]; then
  echo "Usage: $0 <image> [image...]" >&2
  exit 1
fi

if [[ -n "${TRIVY_SEVERITY:-}" && "${TRIVY_SEVERITY}" != "CRITICAL" ]]; then
  echo "Refusing to override TRIVY_SEVERITY away from CRITICAL." >&2
  exit 1
fi
severity="CRITICAL"
for image in "$@"; do
  [[ -n "$image" ]] || {
    echo "Refusing to scan an empty image reference." >&2
    exit 1
  }
  echo "Scanning ${image} for fixable ${severity} vulnerabilities..."
  trivy image \
    --quiet \
    --no-progress \
    --scanners vuln \
    --severity "$severity" \
    --ignore-unfixed \
    --exit-code 1 \
    "$image"
done
echo "Container image vulnerability scan passed for ${#} image(s)."

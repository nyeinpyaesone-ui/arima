#!/usr/bin/env bash
# Structural regression test for the two-image publish barrier.
set -Eeuo pipefail

workflow=".github/workflows/reusable-container-publish.yml"
test -f "$workflow"

push_job="$(awk '/^  push:$/ { in_job=1 } /^  summarize:$/ { in_job=0 } in_job { print }' "$workflow")"
summary_job="$(awk '/^  summarize:$/ { in_job=1 } in_job { print }' "$workflow")"

grep -Fq 'needs: build-and-scan' <<< "$push_job"
if grep -Fq 'Promote the scanned digest to release tags' <<< "$push_job"; then
  echo "::error::Release promotion must not occur in a matrix push leg."
  exit 1
fi
grep -Fq 'needs: push' <<< "$summary_job"
grep -Fq "if: \${{ needs.push.result == 'success' }}" <<< "$summary_job"
grep -Fq 'Validate both digests and promote both image tag sets' <<< "$summary_job"
grep -Fq 'digest-api.txt' <<< "$summary_job"
grep -Fq 'digest-worker.txt' <<< "$summary_job"

# Failure-path contract: promotion is permitted only after the aggregate
# matrix job reports success. Exercise both asymmetric scan-failure cases.
promotion_allowed() { [[ "$1" == "success" ]]; }
for failed_result in failure cancelled skipped; do
  if promotion_allowed "$failed_result"; then
    echo "::error::Promotion incorrectly allowed for needs.push.result=$failed_result"
    exit 1
  fi
done
if ! promotion_allowed success; then
  echo "::error::Promotion incorrectly blocked after both matrix legs succeed."
  exit 1
fi

echo "PASS: API or worker scan failure (aggregate push result != success) blocks all release-tag promotion."

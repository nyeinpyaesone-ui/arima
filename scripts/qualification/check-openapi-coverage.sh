#!/usr/bin/env bash
# Verify that every registered Rust route has a path entry in api/openapi.yaml.
set -Eeuo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$root" <<'PY'
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
spec = (root / "api/openapi.yaml").read_text()
routes = set()
for source in (root / "rust-api/src").rglob("*.rs"):
    text = source.read_text()
    for path, method in re.findall(
        r'\.route\(\s*"([^"]+)"\s*,\s*(get|post|put|patch|delete)\(', text
    ):
        routes.add((path, method))

missing = []
for path, method in sorted(routes):
    # OpenAPI forbids a trailing slash; the Rust preview route uses /app/.
    spec_path = "/app" if path == "/app/" else path
    if f"  {spec_path}:" not in spec:
        missing.append(f"{method} {path}")

operations = spec.count("operationId:")
if missing or operations < len(routes):
    for item in missing:
        print(f"missing OpenAPI path: {item}", file=sys.stderr)
    if operations < len(routes):
        print(
            f"OpenAPI declares {operations} operations for {len(routes)} registered routes",
            file=sys.stderr,
        )
    raise SystemExit(1)

print(f"OpenAPI coverage passed: {len(routes)} registered routes, {operations} declared operations.")
PY

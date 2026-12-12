#!/usr/bin/env bash
# Verify every HTTP method registered by the Rust routers has an OpenAPI operation.
set -Eeuo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$root" <<'PY'
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
spec = (root / "api/openapi.yaml").read_text()


def route_calls(source: str):
    """Yield (path, methods) for balanced Rust Router::route(...) calls."""
    cursor = 0
    while True:
        marker = source.find(".route(", cursor)
        if marker < 0:
            return
        opening = marker + len(".route")
        depth = 1
        in_string = False
        escaped = False
        body_start = opening + 1
        end = body_start
        while end < len(source):
            char = source[end]
            if in_string:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    in_string = False
            elif char == '"':
                in_string = True
            elif char == "(":
                depth += 1
            elif char == ")":
                depth -= 1
                if depth == 0:
                    break
            end += 1
        if depth != 0:
            raise SystemExit(f"unbalanced .route(...) call near byte {marker}")
        body = source[body_start:end]
        match = re.match(r'\s*"((?:\\.|[^"])*)"\s*,', body, re.S)
        if match:
            path = bytes(match.group(1), "utf-8").decode("unicode_escape")
            expression = body[match.end():]
            methods = set(re.findall(r'\b(get|post|put|patch|delete)\s*\(', expression))
            if methods:
                yield path, methods
        cursor = end + 1


def candidate_spec_paths(path: str):
    # OpenAPI forbids a trailing slash; the Rust preview route uses /app/.
    if path == "/app/":
        return ["/app"]
    # Business routers are mounted under /api/v1; these routes are mounted at root.
    if path == "/" or path.startswith(("/health/", "/app/", "/api/")):
        return [path]
    return [path, f"/api/v1{path}"]


def parse_openapi_operations(document: str):
    """Read path keys and HTTP method keys without adding a YAML dependency."""
    operations = {}
    current_path = None
    for line in document.splitlines():
        path_match = re.match(r"^  ([^\s].*):\s*$", line)
        if path_match:
            candidate = path_match.group(1)
            if candidate.startswith("/") or candidate == "/":
                current_path = candidate
                operations.setdefault(current_path, set())
                continue
            current_path = None
            continue
        if current_path is not None:
            method_match = re.match(r"^    (get|post|put|patch|delete):\s*$", line)
            if method_match:
                operations[current_path].add(method_match.group(1))
    return operations


def self_test():
    fixture = '''
        Router::new()
            .route("/combined", get(read).post(create).delete(remove))
            .route(
                "/nested/{id}",
                get(show)
                    .put(|state| async move { state.load().await }),
            );
    '''
    found = {(path, method) for path, methods in route_calls(fixture) for method in methods}
    expected = {
        ("/combined", "get"),
        ("/combined", "post"),
        ("/combined", "delete"),
        ("/nested/{id}", "get"),
        ("/nested/{id}", "put"),
    }
    if found != expected:
        raise SystemExit(f"route parser self-test failed: expected {expected}, got {found}")


self_test()
registered = set()
for source in (root / "rust-api/src").rglob("*.rs"):
    for path, methods in route_calls(source.read_text()):
        for method in methods:
            registered.add((path, method))

spec_operations = parse_openapi_operations(spec)
missing = []
for path, method in sorted(registered):
    candidates = candidate_spec_paths(path)
    matched = next(
        (
            candidate
            for candidate in candidates
            if method in spec_operations.get(candidate, set())
        ),
        None,
    )
    if matched is not None:
        continue
    documented = next(
        (candidate for candidate in candidates if candidate in spec_operations),
        None,
    )
    if documented is None:
        missing.append(f"{method.upper()} {path} (path missing)")
    else:
        missing.append(f"{method.upper()} {path} (operation missing at {documented})")

if missing:
    for item in missing:
        print(f"missing OpenAPI operation: {item}", file=sys.stderr)
    raise SystemExit(1)

declared = sum(len(methods) for methods in spec_operations.values())
print(
    f"OpenAPI coverage passed: {len(registered)} registered Rust HTTP operations "
    f"matched across {len(spec_operations)} documented paths ({declared} declared operations)."
)
PY

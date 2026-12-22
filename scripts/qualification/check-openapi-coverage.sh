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
    """Map path -> method -> x-arima-status without adding a YAML dependency."""
    operations = {}
    current_path = None
    current_method = None
    for line in document.splitlines():
        path_match = re.match(r"^  ([^\s].*):\s*$", line)
        if path_match:
            candidate = path_match.group(1)
            if candidate.startswith("/") or candidate == "/":
                current_path = candidate
                current_method = None
                operations.setdefault(current_path, {})
                continue
            current_path = None
            current_method = None
            continue
        if current_path is not None:
            method_match = re.match(r"^    (get|post|put|patch|delete):\s*$", line)
            if method_match:
                current_method = method_match.group(1)
                operations[current_path][current_method] = None
                continue
            if current_method is not None:
                status_match = re.match(r"^      x-arima-status:\s*(\S+)\s*$", line)
                if status_match:
                    operations[current_path][current_method] = status_match.group(1)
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
    parsed = parse_openapi_operations(
        "  /widgets:\n"
        "    get:\n"
        "      operationId: listWidgets\n"
        "      x-arima-status: implemented\n"
        "    post:\n"
        "      operationId: createWidget\n"
        "      x-arima-status: contract-only\n"
    )
    expected_statuses = {"/widgets": {"get": "implemented", "post": "contract-only"}}
    if parsed != expected_statuses:
        raise SystemExit(
            f"OpenAPI status parser self-test failed: expected {expected_statuses}, got {parsed}"
        )


self_test()
registered = set()
for source in (root / "rust-api/src").rglob("*.rs"):
    for path, methods in route_calls(source.read_text()):
        for method in methods:
            registered.add((path, method))

spec_operations = parse_openapi_operations(spec)

ALLOWED_STATUS = {"implemented", "contract-only"}
problems = []
implemented_operations = set()
contract_only_operations = set()
for path, methods in spec_operations.items():
    for method, status in methods.items():
        if status == "implemented":
            implemented_operations.add((path, method))
        elif status == "contract-only":
            contract_only_operations.add((path, method))
        else:
            problems.append(
                f"{method.upper()} {path} has missing or unsupported x-arima-status: {status!r}"
            )

matched_operations = {}
for path, method in sorted(registered):
    candidates = candidate_spec_paths(path)
    matched = next(
        (
            candidate
            for candidate in candidates
            if method in spec_operations.get(candidate, {})
        ),
        None,
    )
    if matched is None:
        documented = next(
            (candidate for candidate in candidates if candidate in spec_operations),
            None,
        )
        if documented is None:
            problems.append(f"missing OpenAPI operation: {method.upper()} {path} (path missing)")
        else:
            problems.append(
                f"missing OpenAPI operation: {method.upper()} {path} "
                f"(operation missing at {documented})"
            )
        continue
    matched_operations[(matched, method)] = path

for path, method in sorted(implemented_operations):
    if (path, method) not in matched_operations:
        problems.append(
            f"implemented OpenAPI operation has no registered Rust route: {method.upper()} {path}"
        )

for path, method in sorted(contract_only_operations):
    if (path, method) in matched_operations:
        problems.append(
            f"contract-only OpenAPI operation is registered in Rust: {method.upper()} {path} "
            f"(route {matched_operations[(path, method)]})"
        )

if problems:
    for item in problems:
        print(item, file=sys.stderr)
    raise SystemExit(1)

print(
    f"OpenAPI coverage passed: {len(implemented_operations)} implemented OpenAPI operations "
    f"matched by {len(registered)} registered Rust HTTP routes "
    f"(contract-only excluded: {len(contract_only_operations)})."
)
PY

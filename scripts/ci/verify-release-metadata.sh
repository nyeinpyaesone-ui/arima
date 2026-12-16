#!/usr/bin/env bash
# Verify release metadata with real parsers instead of brittle grep/cut.
#
# Without arguments this compares the crate version in rust-api/Cargo.toml
# with info.version in api/openapi.yaml, so drift fails on pull requests.
# With an expected version (release tag without the leading "v") it also
# checks that both files match the tag.
set -Eeuo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
expected_version="${1:-}"

exec python3 - "$repo_root" "$expected_version" <<'PY'
import re
import sys
import tomllib
from pathlib import Path

root = Path(sys.argv[1])
expected = sys.argv[2].strip()

cargo = tomllib.loads((root / "rust-api/Cargo.toml").read_text(encoding="utf-8"))
cargo_version = str(cargo["package"]["version"])

openapi_text = (root / "api/openapi.yaml").read_text(encoding="utf-8")
info_block = re.search(r"(?ms)^info:\n(.*?)(?=^\S)", openapi_text)
if info_block is None:
    raise SystemExit("api/openapi.yaml: missing top-level info block")
version_match = re.search(r"(?m)^  version:\s*(\S+)\s*$", info_block.group(1))
if version_match is None:
    raise SystemExit("api/openapi.yaml: missing info.version")
openapi_version = version_match.group(1)

semver = re.compile(r"\d+\.\d+\.\d+")
for label, version in (
    ("rust-api/Cargo.toml package.version", cargo_version),
    ("api/openapi.yaml info.version", openapi_version),
):
    if semver.fullmatch(version) is None:
        raise SystemExit(f"{label} is not MAJOR.MINOR.PATCH: {version!r}")

if cargo_version != openapi_version:
    raise SystemExit(
        "version drift: rust-api/Cargo.toml has "
        f"{cargo_version!r} but api/openapi.yaml has {openapi_version!r}"
    )

if expected and expected != cargo_version:
    raise SystemExit(
        f"release tag version {expected!r} does not match "
        f"package version {cargo_version!r}"
    )

print(f"release metadata consistent at {cargo_version}")
PY

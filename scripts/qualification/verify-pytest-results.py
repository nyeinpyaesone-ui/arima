#!/usr/bin/env python3
"""Assert that critical pytest tests actually executed and were not skipped.

Parses pytest's JUnit XML output and fails when required nodeids are absent or
do not have a passing outcome. With --forbid-skipped, any skipped test fails the
qualification so missing database configuration cannot silently pass CI.
"""

from __future__ import annotations

import argparse
import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def normalize_required_nodeid(nodeid: str) -> str:
    if "::" not in nodeid:
        return nodeid
    path, rest = nodeid.split("::", 1)
    if not path.endswith(".py"):
        return nodeid
    module = path[:-3].replace("/", ".")
    if "::" in rest:
        class_name, test_name = rest.rsplit("::", 1)
        return f"{module}.{class_name.replace('::', '.')}::{test_name}"
    return f"{module}::{rest}"


def case_nodeid(case: ET.Element) -> str:
    classname = case.attrib.get("classname", "")
    name = case.attrib.get("name", "")
    if classname:
        return f"{classname}::{name}"
    file_name = case.attrib.get("file", "")
    if file_name:
        return f"{file_name[:-3].replace('/', '.')}::{name}"
    return name


def case_outcome(case: ET.Element) -> str:
    if case.find("failure") is not None or case.find("error") is not None:
        return "failed"
    if case.find("skipped") is not None:
        return "skipped"
    return "passed"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--junitxml", required=True, type=Path)
    parser.add_argument(
        "--require",
        action="append",
        default=[],
        help="Pytest nodeid that must be present and pass (repeatable)",
    )
    parser.add_argument(
        "--forbid-skipped",
        action="store_true",
        help="Fail if any testcase was skipped",
    )
    args = parser.parse_args()

    try:
        root = ET.parse(args.junitxml).getroot()
    except (OSError, ET.ParseError) as error:
        print(f"Could not read pytest JUnit XML: {error}", file=sys.stderr)
        return 1

    cases = list(root.iter("testcase"))
    if not cases:
        print("Pytest JUnit XML contains no testcase results", file=sys.stderr)
        return 1

    outcomes: dict[str, str] = {}
    skipped: list[str] = []
    for case in cases:
        nodeid = case_nodeid(case)
        outcome = case_outcome(case)
        if outcome == "skipped":
            skipped.append(nodeid)
        previous = outcomes.get(nodeid)
        if previous is None or outcome == "failed":
            outcomes[nodeid] = outcome

    errors: list[str] = []
    if args.forbid_skipped and skipped:
        errors.append(
            "Skipped tests are forbidden in required CI: " + ", ".join(sorted(skipped))
        )
    for required in args.require:
        normalized = normalize_required_nodeid(required)
        outcome = outcomes.get(normalized)
        if outcome is None:
            errors.append(f"Required test did not run: {required}")
        elif outcome != "passed":
            errors.append(f"Required test did not pass ({outcome}): {required}")

    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1

    print(
        f"Verified {len(cases)} pytest results; "
        f"{len(args.require)} required critical tests passed; 0 skipped."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

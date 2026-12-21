#!/usr/bin/env python3
"""Resolve the single Alembic head revision from the migration graph.

Stdlib-only: parses module-level ``revision``/``down_revision`` assignments in
``migrations/versions/*.py`` with ``ast`` (no alembic import, no database).
Prints the head revision ID to stdout; exits non-zero when the graph has zero
or multiple heads, because ``alembic upgrade head`` is ambiguous in both cases.

Usage: resolve-alembic-head.py [repo-root]   (default: repository containing
this script; mirrors scripts/ci/verify-release-metadata.sh path convention).
"""

import ast
import sys
from pathlib import Path


def module_assignments(tree):
    """Yield (name, value-node) for top-level simple and annotated assignments."""
    for node in tree.body:
        if isinstance(node, ast.Assign) and len(node.targets) == 1:
            target = node.targets[0]
            if isinstance(target, ast.Name):
                yield target.id, node.value
        elif (
            isinstance(node, ast.AnnAssign)
            and isinstance(node.target, ast.Name)
            and node.value is not None
        ):
            yield node.target.id, node.value


def revision_id(value_node, path):
    if isinstance(value_node, ast.Constant) and isinstance(value_node.value, str):
        return value_node.value
    raise SystemExit(f"{path}: expected a string revision literal, got {ast.dump(value_node)}")


def parent_ids(value_node, path):
    if isinstance(value_node, ast.Constant) and value_node.value is None:
        return []
    if isinstance(value_node, (ast.Tuple, ast.List)):
        return [revision_id(item, path) for item in value_node.elts]
    return [revision_id(value_node, path)]


def main():
    if len(sys.argv) > 2:
        raise SystemExit("usage: resolve-alembic-head.py [repo-root]")
    root = (
        Path(sys.argv[1]).resolve()
        if len(sys.argv) == 2
        else Path(__file__).resolve().parent.parent.parent
    )
    versions_dir = root / "migrations" / "versions"
    if not versions_dir.is_dir():
        raise SystemExit(f"missing migration graph: {versions_dir}")

    revisions = {}
    parents = set()
    for path in sorted(versions_dir.glob("*.py")):
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        revision = None
        down = None
        for name, value in module_assignments(tree):
            if name == "revision" and revision is None:
                revision = revision_id(value, path)
            elif name == "down_revision" and down is None:
                down = parent_ids(value, path)
        if revision is None:
            raise SystemExit(f"{path}: missing module-level revision assignment")
        if revision in revisions:
            raise SystemExit(
                f"duplicate revision {revision!r}: {revisions[revision]} and {path}"
            )
        revisions[revision] = path
        parents.update(down or [])

    unknown = parents - set(revisions)
    if unknown:
        raise SystemExit(
            "down_revision references unknown revisions: " + ", ".join(sorted(unknown))
        )

    heads = sorted(set(revisions) - parents)
    if len(heads) != 1:
        raise SystemExit(
            f"expected exactly one Alembic head, found {len(heads)}: "
            + (", ".join(heads) if heads else "(none)")
        )
    print(heads[0])


if __name__ == "__main__":
    main()
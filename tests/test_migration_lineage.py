from __future__ import annotations

import ast
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSIONS = ROOT / "migrations/versions"


def _load_revisions() -> list[tuple[Path, str, tuple[str, ...]]]:
    revisions: list[tuple[Path, str, tuple[str, ...]]] = []
    for path in sorted(VERSIONS.glob("*.py")):
        tree = ast.parse(path.read_text(encoding="utf-8"))
        revision = None
        down_revision = None
        for node in tree.body:
            if (
                isinstance(node, ast.Assign)
                and len(node.targets) == 1
                and isinstance(node.targets[0], ast.Name)
            ):
                if node.targets[0].id == "revision":
                    revision = ast.literal_eval(node.value)
                elif node.targets[0].id == "down_revision":
                    down_revision = ast.literal_eval(node.value)
        assert isinstance(revision, str), f"{path} must declare a string revision"
        if down_revision is None:
            parents: tuple[str, ...] = ()
        elif isinstance(down_revision, str):
            parents = (down_revision,)
        else:
            parents = tuple(down_revision)
        revisions.append((path, revision, parents))
    return revisions


def test_alembic_lineage_has_one_head_at_expected_revision() -> None:
    revisions = _load_revisions()
    by_revision = {revision: (path, parents) for path, revision, parents in revisions}
    assert len(by_revision) == len(revisions), "duplicate Alembic revision identifiers found"

    referenced: set[str] = set()
    for path, revision, parents in revisions:
        for parent in parents:
            assert parent in by_revision, (
                f"{path.name} references unknown down_revision {parent!r}"
            )
            referenced.add(parent)

    heads = sorted(set(by_revision) - referenced)
    assert heads == ["0044_pos_variance_approval"], f"unexpected Alembic heads: {heads}"
    assert by_revision["0027_idempotency_retention"][1] == ("0026_supplier_advances_force_rls",)
    assert by_revision["0028_ai_provenance"][1] == ("0027_idempotency_retention",)
    assert by_revision["0029_stock_reconciliation_repair"][1] == ("0028_ai_provenance",)
    assert by_revision["0030_audit_chain"][1] == ("0029_stock_reconciliation_repair",)
    assert by_revision["0031_ar_collections"][1] == ("0030_audit_chain",)
    assert by_revision["0032_budget_encumbrance"][1] == ("0031_ar_collections",)
    assert by_revision["0033_inventory_cycle_counts"][1] == ("0032_budget_encumbrance",)
    assert by_revision["0034_budget_cycle_mediators"][1] == ("0033_inventory_cycle_counts",)
    assert by_revision["0035_ap_payment_controls"][1] == ("0034_budget_cycle_mediators",)
    assert by_revision["0036_ai_least_privilege"][1] == ("0035_ap_payment_controls",)
    assert by_revision["0037_ap_hold_segregation"][1] == ("0036_ai_least_privilege",)
    assert by_revision["0038_ai_inventory_search_tool"][1] == ("0037_ap_hold_segregation",)
    assert by_revision["0039_lot_serial_expiry"][1] == ("0038_ai_inventory_search_tool",)
    assert by_revision["0040_uom_integration_procurement"][1] == ("0039_lot_serial_expiry",)
    assert by_revision["0041_credit_notes"][1] == ("0040_uom_integration_procurement",)
    assert by_revision["0042_stock_movement_reversal"][1] == ("0041_credit_notes",)
    assert by_revision["0043_pos_webhook_events"][1] == ("0042_stock_movement_reversal",)
    assert by_revision["0044_pos_variance_approval"][1] == ("0043_pos_webhook_events",)

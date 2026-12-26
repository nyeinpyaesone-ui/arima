"""Least-privilege AI grants for the inventory search tool.

Revision ID: 0038_ai_inventory_search_tool
Revises: 0037_ap_hold_segregation

Forward-only for AI role grants: this revision revokes every prior schema,
table, sequence and function privilege from the AI role before granting only
schema USAGE and column SELECT on the two column sets the allowlisted read-only
AI tools read:

* suppliers: id, tenant_id, code, name, is_active   (procurement.search_suppliers)
* inventory_items: id, tenant_id, sku, name, base_uom, is_active  (inventory.search_items)

tenant_id is included on both tables because each tool's query filters by the
caller's tenant (`WHERE tenant_id = $1`) and the arima_ai role must hold column
SELECT on it for forced RLS to apply.

Prior grants are not captured, so the downgrade restores the last known good
supplier-only grant set (suppliers: id, tenant_id, code, name, is_active) — the
minimal grants that keep procurement.search_suppliers functioning — and removes
inventory_items access. It does not reconstruct 0036 exactly because 0036
omitted tenant_id, which broke the supplier search execution path.
"""

import os
import re

from alembic import op

revision = "0038_ai_inventory_search_tool"
down_revision = "0037_ap_hold_segregation"
branch_labels = None
depends_on = None
AI_ROLE_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


SUPPLIER_COLUMNS = ("id", "tenant_id", "code", "name", "is_active")
INVENTORY_ITEM_COLUMNS = ("id", "tenant_id", "sku", "name", "base_uom", "is_active")


def _ai_identifier():
    ai_role = os.environ.get("ARIMA_DB_AI_USER", "arima_ai").strip()
    if not ai_role:
        ai_role = "arima_ai"
    if AI_ROLE_IDENTIFIER.fullmatch(ai_role) is None:
        raise ValueError(
            "ARIMA_DB_AI_USER must match [A-Za-z_][A-Za-z0-9_]*; "
            "refusing to interpolate an unsafe role identifier"
        )
    return ai_role, op.get_bind().dialect.identifier_preparer.quote(ai_role)


def _ai_literal(ai_role_raw: str) -> str:
    """Return ai_role_raw safely escaped as a SQL single-quoted string literal."""

    return "'" + ai_role_raw.replace("'", "''") + "'"


def _conditional_sql(ai_role_raw: str, ai_role: str, statements: list[str]) -> str:
    """Wrap statements in a DO block that only runs if the AI role exists.

    DDL inside PL/pgSQL must be executed via EXECUTE (dynamic SQL).
    """
    execute_lines = "\n".join(
        f"            EXECUTE $exec${stmt}$exec$;" for stmt in statements
    )
    return f"""
    DO $$
    BEGIN
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {_ai_literal(ai_role_raw)}) THEN
{execute_lines}
        END IF;
    END
    $$;
    """


def upgrade():
    ai_role_raw, ai_role = _ai_identifier()

    supplier_cols = ", ".join(SUPPLIER_COLUMNS)
    inventory_cols = ", ".join(INVENTORY_ITEM_COLUMNS)

    op.execute(
        _conditional_sql(
            ai_role_raw,
            ai_role,
            [
                f"REVOKE ALL ON SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}",
                f"GRANT USAGE ON SCHEMA public TO {ai_role}",
                f"GRANT SELECT ({supplier_cols}) ON TABLE public.suppliers TO {ai_role}",
                f"GRANT SELECT ({inventory_cols}) ON TABLE public.inventory_items TO {ai_role}",
            ],
        )
    )


def downgrade():
    """Restore the supplier-only grant set that keeps procurement.search_suppliers
    functioning, and remove inventory_items access.

    Does not reconstruct 0036 exactly: 0036 granted suppliers(id, code, name,
    is_active) without tenant_id, which broke the supplier search execution
    path (the query filters WHERE tenant_id = $1). tenant_id is therefore kept
    in the supplier grant set here.
    """
    ai_role_raw, ai_role = _ai_identifier()
    supplier_cols = ", ".join(SUPPLIER_COLUMNS)

    op.execute(
        _conditional_sql(
            ai_role_raw,
            ai_role,
            [
                f"REVOKE ALL ON SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}",
                f"GRANT USAGE ON SCHEMA public TO {ai_role}",
                f"GRANT SELECT ({supplier_cols}) ON TABLE public.suppliers TO {ai_role}",
            ],
        )
    )

"""Add audited stock projection reconciliation repair function and permission.

Revision ID: 0029_stock_reconciliation_repair
Revises: 0028_ai_provenance
"""

import os

from alembic import op

revision = "0029_stock_reconciliation_repair"
down_revision = "0028_ai_provenance"
branch_labels = None
depends_on = None


FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_repair_stock_balances(p_tenant_id uuid)
RETURNS TABLE (
    out_warehouse_id uuid,
    out_item_id uuid,
    out_previous_on_hand numeric,
    out_ledger_on_hand numeric,
    out_previous_reserved numeric,
    out_active_reserved numeric
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_context_tenant uuid;
    v_previous_on_hand numeric;
    v_previous_reserved numeric;
    r record;
BEGIN
    v_context_tenant := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
    IF p_tenant_id IS NULL OR v_context_tenant IS NULL OR v_context_tenant <> p_tenant_id THEN
        RAISE EXCEPTION 'stock repair tenant context mismatch';
    END IF;

    PERFORM 1
      FROM public.stock_balances AS b
     WHERE b.tenant_id = p_tenant_id
     ORDER BY b.warehouse_id, b.item_id
     FOR UPDATE;

    FOR r IN
        WITH movement_totals AS (
            SELECT m.tenant_id, m.warehouse_id, m.item_id,
                   SUM(CASE WHEN m.direction = 'IN' THEN m.quantity ELSE -m.quantity END) AS on_hand
              FROM public.stock_movements AS m
             WHERE m.tenant_id = p_tenant_id
             GROUP BY m.tenant_id, m.warehouse_id, m.item_id
        ),
        reservation_totals AS (
            SELECT s.tenant_id, s.warehouse_id, s.item_id,
                   SUM(s.quantity) FILTER (WHERE s.status = 'ACTIVE') AS reserved
              FROM public.stock_reservations AS s
             WHERE s.tenant_id = p_tenant_id
             GROUP BY s.tenant_id, s.warehouse_id, s.item_id
        ),
        balance_keys AS (
            SELECT b.tenant_id, b.warehouse_id, b.item_id
              FROM public.stock_balances AS b
             WHERE b.tenant_id = p_tenant_id
            UNION
            SELECT m.tenant_id, m.warehouse_id, m.item_id
              FROM movement_totals AS m
            UNION
            SELECT s.tenant_id, s.warehouse_id, s.item_id
              FROM reservation_totals AS s
        )
        SELECT k.warehouse_id,
               k.item_id,
               COALESCE(b.quantity_on_hand, 0) AS balance_on_hand,
               COALESCE(m.on_hand, 0) AS ledger_on_hand,
               COALESCE(b.quantity_reserved, 0) AS balance_reserved,
               COALESCE(s.reserved, 0) AS active_reserved
          FROM balance_keys AS k
          LEFT JOIN public.stock_balances AS b
            ON b.tenant_id = k.tenant_id
           AND b.warehouse_id = k.warehouse_id
           AND b.item_id = k.item_id
          LEFT JOIN movement_totals AS m
            ON m.tenant_id = k.tenant_id
           AND m.warehouse_id = k.warehouse_id
           AND m.item_id = k.item_id
          LEFT JOIN reservation_totals AS s
            ON s.tenant_id = k.tenant_id
           AND s.warehouse_id = k.warehouse_id
           AND s.item_id = k.item_id
         WHERE COALESCE(b.quantity_on_hand, 0) <> COALESCE(m.on_hand, 0)
            OR COALESCE(b.quantity_reserved, 0) <> COALESCE(s.reserved, 0)
         ORDER BY k.warehouse_id, k.item_id
    LOOP
        v_previous_on_hand := r.balance_on_hand;
        v_previous_reserved := r.balance_reserved;

        INSERT INTO public.stock_balances
            (id, tenant_id, warehouse_id, item_id,
             quantity_on_hand, quantity_reserved, updated_at)
        VALUES
            (gen_random_uuid(), p_tenant_id, r.warehouse_id, r.item_id,
             r.ledger_on_hand, r.active_reserved, now())
        ON CONFLICT (tenant_id, warehouse_id, item_id)
        DO UPDATE SET
            quantity_on_hand = EXCLUDED.quantity_on_hand,
            quantity_reserved = EXCLUDED.quantity_reserved,
            updated_at = now();

        out_warehouse_id := r.warehouse_id;
        out_item_id := r.item_id;
        out_previous_on_hand := v_previous_on_hand;
        out_ledger_on_hand := r.ledger_on_hand;
        out_previous_reserved := v_previous_reserved;
        out_active_reserved := r.active_reserved;
        RETURN NEXT;
    END LOOP;
    RETURN;
END;
$$
"""


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError(
            "ARIMA_DB_RUNTIME_USER is required for the stock reconciliation migration"
        )
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.execute(FUNCTION_SQL)
    op.execute(
        "REVOKE ALL ON FUNCTION public.arima_repair_stock_balances(uuid) FROM PUBLIC"
    )
    op.execute(
        f"GRANT EXECUTE ON FUNCTION public.arima_repair_stock_balances(uuid) TO {_runtime_identifier()}"
    )
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('60000000-0000-4000-8000-000000000011', 'inventory.stock.reconcile', 'Repair stock balance projections from movement and reservation ledgers')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'inventory.stock.reconcile'")
    op.execute("DROP FUNCTION IF EXISTS public.arima_repair_stock_balances(uuid)")

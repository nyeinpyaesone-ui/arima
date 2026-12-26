"""Add lot/serial/expiry traceability to stock movements.

Revision ID: 0039_lot_serial_expiry_traceability
Revises: 0038_ai_inventory_search_tool
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0039_lot_serial_expiry_traceability"
down_revision = "0038_ai_inventory_search_tool"
branch_labels = None
depends_on = None


def upgrade():
    op.add_column(
        "stock_movements",
        sa.Column("lot_number", sa.String(64), nullable=True),
    )
    op.add_column(
        "stock_movements",
        sa.Column("serial_number", sa.String(128), nullable=True),
    )
    op.add_column(
        "stock_movements",
        sa.Column("expiry_date", sa.Date(), nullable=True),
    )

    op.create_index(
        "ix_stock_movements_tenant_lot",
        "stock_movements",
        ["tenant_id", "lot_number"],
    )
    op.create_index(
        "ix_stock_movements_tenant_serial",
        "stock_movements",
        ["tenant_id", "serial_number"],
    )
    op.create_index(
        "ix_stock_movements_tenant_expiry",
        "stock_movements",
        ["tenant_id", "expiry_date"],
    )

    op.create_check_constraint(
        "ck_stock_movements_expiry_future",
        "stock_movements",
        "expiry_date IS NULL OR expiry_date >= CURRENT_DATE",
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
          ('71000000-0000-4000-8000-000000000001', 'inventory.stock.trace.read', 'Read lot/serial/expiry traceability records'),
          ('71000000-0000-4000-8000-000000000002', 'inventory.stock.trace.write', 'Record lot/serial/expiry on stock movements'),
          ('72000000-0000-4000-8000-000000000001', 'procurement.purchase_orders.cancel', 'Cancel a draft or approved purchase order')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code IN ('inventory.stock.trace.read','inventory.stock.trace.write','procurement.purchase_orders.cancel'))"
    )
    op.execute(
        "DELETE FROM permissions WHERE code IN ('inventory.stock.trace.read','inventory.stock.trace.write','procurement.purchase_orders.cancel')"
    )
    op.drop_constraint("ck_stock_movements_expiry_future", "stock_movements", type_="check")
    op.drop_index("ix_stock_movements_tenant_expiry", table_name="stock_movements")
    op.drop_index("ix_stock_movements_tenant_serial", table_name="stock_movements")
    op.drop_index("ix_stock_movements_tenant_lot", table_name="stock_movements")
    op.execute("ALTER TABLE stock_movements DROP COLUMN IF EXISTS expiry_date")
    op.execute("ALTER TABLE stock_movements DROP COLUMN IF EXISTS serial_number")
    op.execute("ALTER TABLE stock_movements DROP COLUMN IF EXISTS lot_number")

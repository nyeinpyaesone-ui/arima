"""Add UOM to purchase orders and goods receipts; add lot/serial/expiry tracking."""
import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0038_procurement_uom_lot_serial"
down_revision = "0037_ap_hold_segregation"
branch_labels = None
depends_on = None


def upgrade():
    # Add uom_id to purchase_order_lines (FK to units_of_measure)
    op.add_column(
        "purchase_order_lines",
        sa.Column("uom_id", postgresql.UUID(as_uuid=True)),
    )
    op.create_foreign_key(
        "fk_pol_uom",
        "purchase_order_lines",
        "units_of_measure",
        ["tenant_id", "uom_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    # Add uom_id, lot_number, serial_number, expiry_date to goods_receipt_lines
    op.add_column(
        "goods_receipt_lines",
        sa.Column("uom_id", postgresql.UUID(as_uuid=True)),
    )
    op.add_column(
        "goods_receipt_lines",
        sa.Column("lot_number", sa.String(64)),
    )
    op.add_column(
        "goods_receipt_lines",
        sa.Column("serial_number", sa.String(128)),
    )
    op.add_column(
        "goods_receipt_lines",
        sa.Column("expiry_date", sa.Date()),
    )
    op.create_foreign_key(
        "fk_grl_uom",
        "goods_receipt_lines",
        "units_of_measure",
        ["tenant_id", "uom_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    # Unique constraint on serial_number per item per tenant
    op.create_unique_constraint(
        "uq_goods_receipt_lines_serial",
        "goods_receipt_lines",
        ["tenant_id", "item_id", "serial_number"],
    )
    # Index for lot/expiry queries
    op.create_index(
        "ix_grl_lot_expiry",
        "goods_receipt_lines",
        ["tenant_id", "item_id", "lot_number", "expiry_date"],
    )

    # Add permission for purchase order cancellation
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('98000000-0000-4000-8000-000000000001',
         'procurement.purchase_orders.cancel',
         'Cancel purchase orders')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM permissions WHERE code = 'procurement.purchase_orders.cancel'"
    )
    op.execute(
        "DELETE FROM permissions WHERE id = '98000000-0000-4000-8000-000000000001'"
    )
    op.drop_index("ix_grl_lot_expiry", table_name="goods_receipt_lines")
    op.drop_constraint(
        "uq_goods_receipt_lines_serial", "goods_receipt_lines", type_="unique"
    )
    op.drop_constraint("fk_grl_uom", "goods_receipt_lines", type_="foreignkey")
    op.drop_column("goods_receipt_lines", "expiry_date")
    op.drop_column("goods_receipt_lines", "serial_number")
    op.drop_column("goods_receipt_lines", "lot_number")
    op.drop_column("goods_receipt_lines", "uom_id")
    op.drop_constraint("fk_pol_uom", "purchase_order_lines", type_="foreignkey")
    op.drop_column("purchase_order_lines", "uom_id")
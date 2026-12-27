"""Add UOM columns to purchase order lines and goods receipt lines.

Revision ID: 0040_uom_integration_procurement
Revises: 0039_lot_serial_expiry
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0040_uom_integration_procurement"
down_revision = "0039_lot_serial_expiry"
branch_labels = None
depends_on = None


def upgrade():
    # Add UOM reference to purchase order lines so ordered quantities carry an
    # explicit unit of measure.
    op.add_column(
        "purchase_order_lines",
        sa.Column("uom_id", postgresql.UUID(as_uuid=True), nullable=True),
    )
    op.create_foreign_key(
        "fk_purchase_order_lines_uom_id_tenant",
        "purchase_order_lines",
        "units_of_measure",
        ["tenant_id", "uom_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_index(
        "ix_purchase_order_lines_tenant_uom",
        "purchase_order_lines",
        ["tenant_id", "uom_id"],
    )

    # Add UOM reference to goods receipt lines so received quantities carry an
    # explicit unit of measure.
    op.add_column(
        "goods_receipt_lines",
        sa.Column("uom_id", postgresql.UUID(as_uuid=True), nullable=True),
    )
    op.create_foreign_key(
        "fk_goods_receipt_lines_uom_id_tenant",
        "goods_receipt_lines",
        "units_of_measure",
        ["tenant_id", "uom_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_index(
        "ix_goods_receipt_lines_tenant_uom",
        "goods_receipt_lines",
        ["tenant_id", "uom_id"],
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
          ('74000000-0000-4000-8000-000000000001', 'inventory.uom.conversion.read', 'Read item UOM conversions'),
          ('74000000-0000-4000-8000-000000000002', 'inventory.uom.conversion.write', 'Create item UOM conversions')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code IN ('inventory.uom.conversion.read','inventory.uom.conversion.write'))"
    )
    op.execute(
        "DELETE FROM permissions WHERE code IN ('inventory.uom.conversion.read','inventory.uom.conversion.write')"
    )
    op.drop_index("ix_goods_receipt_lines_tenant_uom", table_name="goods_receipt_lines")
    op.execute("ALTER TABLE goods_receipt_lines DROP CONSTRAINT IF EXISTS fk_goods_receipt_lines_uom_id_tenant")
    op.execute("ALTER TABLE goods_receipt_lines DROP COLUMN IF EXISTS uom_id")
    op.drop_index("ix_purchase_order_lines_tenant_uom", table_name="purchase_order_lines")
    op.execute("ALTER TABLE purchase_order_lines DROP CONSTRAINT IF EXISTS fk_purchase_order_lines_uom_id_tenant")
    op.execute("ALTER TABLE purchase_order_lines DROP COLUMN IF EXISTS uom_id")

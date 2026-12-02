"""Add fulfillment shipments, sales returns and purchase returns."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0011_fulfillment_returns"
down_revision = "0010_pos_core"
branch_labels = None
depends_on = None

TABLES = (
    "sales_shipments", "sales_shipment_lines", "sales_returns",
    "sales_return_lines", "purchase_returns", "purchase_return_lines",
)

PERMISSIONS = (
    ("92000000-0000-4000-8000-000000000001", "fulfillment.shipments.read", "Read sales shipments"),
    ("92000000-0000-4000-8000-000000000002", "fulfillment.shipments.create", "Create and post sales shipments"),
    ("92000000-0000-4000-8000-000000000003", "sales.returns.read", "Read sales returns"),
    ("92000000-0000-4000-8000-000000000004", "sales.returns.create", "Create and post sales returns"),
    ("92000000-0000-4000-8000-000000000005", "procurement.returns.read", "Read purchase returns"),
    ("92000000-0000-4000-8000-000000000006", "procurement.returns.create", "Create and post purchase returns"),
    ("92000000-0000-4000-8000-000000000007", "sales.orders.confirm", "Confirm sales orders"),
)

def _table(name, *columns, constraints=()):
    op.create_table(
        name,
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        *columns,
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name=f"uq_{name}_tenant_id"),
        *constraints,
    )

def upgrade():
    _table(
        "sales_shipments",
        sa.Column("sales_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("shipment_number", sa.String(48), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("posted_at", sa.DateTime(timezone=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "sales_order_id"], ["sales_orders.tenant_id", "sales_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "shipment_number", name="uq_sales_shipments_number"),
            sa.CheckConstraint("(status='DRAFT' AND posted_at IS NULL) OR (status='POSTED' AND posted_at IS NOT NULL) OR status='CANCELLED'", name="ck_sales_shipments_state"),
        ),
    )
    _table(
        "sales_shipment_lines",
        sa.Column("shipment_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("sales_order_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("stock_movement_id", postgresql.UUID(as_uuid=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "shipment_id"], ["sales_shipments.tenant_id", "sales_shipments.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "sales_order_line_id"], ["sales_order_lines.tenant_id", "sales_order_lines.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "stock_movement_id"], ["stock_movements.tenant_id", "stock_movements.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "shipment_id", "sales_order_line_id", name="uq_sales_shipment_order_line"),
            sa.CheckConstraint("quantity > 0", name="ck_sales_shipment_line_quantity"),
        ),
    )
    _table(
        "sales_returns",
        sa.Column("sales_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("shipment_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("return_number", sa.String(48), nullable=False),
        sa.Column("reason", sa.String(255), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("posted_at", sa.DateTime(timezone=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "sales_order_id"], ["sales_orders.tenant_id", "sales_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "shipment_id"], ["sales_shipments.tenant_id", "sales_shipments.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "return_number", name="uq_sales_returns_number"),
            sa.CheckConstraint("(status='DRAFT' AND posted_at IS NULL) OR (status='POSTED' AND posted_at IS NOT NULL) OR status='CANCELLED'", name="ck_sales_returns_state"),
        ),
    )
    _table(
        "sales_return_lines",
        sa.Column("return_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("shipment_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("stock_movement_id", postgresql.UUID(as_uuid=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "return_id"], ["sales_returns.tenant_id", "sales_returns.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "shipment_line_id"], ["sales_shipment_lines.tenant_id", "sales_shipment_lines.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "stock_movement_id"], ["stock_movements.tenant_id", "stock_movements.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "return_id", "shipment_line_id", name="uq_sales_return_shipment_line"),
            sa.CheckConstraint("quantity > 0", name="ck_sales_return_line_quantity"),
        ),
    )
    _table(
        "purchase_returns",
        sa.Column("purchase_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("goods_receipt_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("return_number", sa.String(48), nullable=False),
        sa.Column("reason", sa.String(255), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("posted_at", sa.DateTime(timezone=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "purchase_order_id"], ["purchase_orders.tenant_id", "purchase_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "goods_receipt_id"], ["goods_receipts.tenant_id", "goods_receipts.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "return_number", name="uq_purchase_returns_number"),
            sa.CheckConstraint("(status='DRAFT' AND posted_at IS NULL) OR (status='POSTED' AND posted_at IS NOT NULL) OR status='CANCELLED'", name="ck_purchase_returns_state"),
        ),
    )
    _table(
        "purchase_return_lines",
        sa.Column("return_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("goods_receipt_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("stock_movement_id", postgresql.UUID(as_uuid=True)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "return_id"], ["purchase_returns.tenant_id", "purchase_returns.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "goods_receipt_line_id"], ["goods_receipt_lines.tenant_id", "goods_receipt_lines.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "stock_movement_id"], ["stock_movements.tenant_id", "stock_movements.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "return_id", "goods_receipt_line_id", name="uq_purchase_return_receipt_line"),
            sa.CheckConstraint("quantity > 0", name="ck_purchase_return_line_quantity"),
        ),
    )
    for table in TABLES:
        op.create_index(f"ix_{table}_tenant", table, ["tenant_id"])
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """)
    op.execute("INSERT INTO permissions (id,code,description) VALUES " + ", ".join(
        f"('{i}','{code}','{description}')" for i,code,description in PERMISSIONS
    ) + " ON CONFLICT (code) DO NOTHING")

def downgrade():
    op.execute("DELETE FROM permissions WHERE code LIKE 'procurement.returns.%' OR code = 'sales.orders.confirm'")
    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.drop_index(f"ix_{table}_tenant", table_name=table)
        op.drop_table(table)

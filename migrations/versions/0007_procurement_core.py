"""Add tenant-scoped procurement suppliers, purchase orders and posted receipts."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0007_procurement_core"
down_revision = "0006_accounting_period_overlap"
branch_labels = None
depends_on = None

TABLES = (
    "suppliers",
    "purchase_orders",
    "purchase_order_lines",
    "goods_receipts",
    "goods_receipt_lines",
)


def upgrade():
    op.create_table(
        "suppliers",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(180), nullable=False),
        sa.Column("email", sa.String(254)),
        sa.Column("tax_identifier", sa.String(80)),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_suppliers_tenant_id"),
        sa.UniqueConstraint("tenant_id", "code", name="uq_suppliers_tenant_code"),
    )
    op.create_index("ix_suppliers_tenant_active", "suppliers", ["tenant_id", "is_active"])

    op.create_table(
        "purchase_orders",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("supplier_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("order_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("status", sa.String(24), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("approved_by", postgresql.UUID(as_uuid=True)),
        sa.Column("approved_at", sa.DateTime(timezone=True)),
        sa.ForeignKeyConstraint(["tenant_id", "supplier_id"], ["suppliers.tenant_id", "suppliers.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "approved_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_purchase_orders_tenant_id"),
        sa.UniqueConstraint("tenant_id", "order_number", name="uq_purchase_orders_tenant_number"),
        sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_purchase_orders_currency"),
        sa.CheckConstraint("status IN ('DRAFT','APPROVED','PARTIALLY_RECEIVED','RECEIVED','CANCELLED')", name="ck_purchase_orders_status"),
    )
    op.create_index("ix_purchase_orders_tenant_status_created", "purchase_orders", ["tenant_id", "status", "created_at"])

    op.create_table(
        "purchase_order_lines",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("purchase_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("quantity_ordered", sa.Numeric(20, 4), nullable=False),
        sa.Column("quantity_received", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.ForeignKeyConstraint(["tenant_id", "purchase_order_id"], ["purchase_orders.tenant_id", "purchase_orders.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_purchase_order_lines_tenant_id"),
        sa.UniqueConstraint("tenant_id", "purchase_order_id", "line_number", name="uq_purchase_order_lines_number"),
        sa.CheckConstraint("line_number > 0", name="ck_purchase_order_lines_number"),
        sa.CheckConstraint("quantity_ordered > 0 AND quantity_received >= 0 AND quantity_received <= quantity_ordered", name="ck_purchase_order_lines_quantity"),
        sa.CheckConstraint("unit_price >= 0", name="ck_purchase_order_lines_unit_price"),
    )
    op.create_index("ix_purchase_order_lines_tenant_order", "purchase_order_lines", ["tenant_id", "purchase_order_id"])

    op.create_table(
        "goods_receipts",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("purchase_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("receipt_number", sa.String(48), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="POSTED"),
        sa.Column("received_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("received_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id", "purchase_order_id"], ["purchase_orders.tenant_id", "purchase_orders.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "received_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_goods_receipts_tenant_id"),
        sa.UniqueConstraint("tenant_id", "receipt_number", name="uq_goods_receipts_number"),
        sa.CheckConstraint("status = 'POSTED'", name="ck_goods_receipts_posted"),
    )
    op.create_index("ix_goods_receipts_tenant_order", "goods_receipts", ["tenant_id", "purchase_order_id", "received_at"])

    op.create_unique_constraint("uq_stock_movements_tenant_id", "stock_movements", ["tenant_id", "id"])

    op.create_table(
        "goods_receipt_lines",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("goods_receipt_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("purchase_order_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("stock_movement_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.ForeignKeyConstraint(["tenant_id", "goods_receipt_id"], ["goods_receipts.tenant_id", "goods_receipts.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "purchase_order_line_id"], ["purchase_order_lines.tenant_id", "purchase_order_lines.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "stock_movement_id"], ["stock_movements.tenant_id", "stock_movements.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_goods_receipt_lines_tenant_id"),
        sa.UniqueConstraint("tenant_id", "stock_movement_id", name="uq_goods_receipt_lines_stock_movement"),
        sa.CheckConstraint("quantity > 0", name="ck_goods_receipt_lines_quantity"),
    )
    op.create_index("ix_goods_receipt_lines_tenant_receipt", "goods_receipt_lines", ["tenant_id", "goods_receipt_id"])

    for table in TABLES:
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """)

    op.execute("""
        CREATE FUNCTION arima_reject_posted_goods_receipt_mutation()
        RETURNS trigger LANGUAGE plpgsql
        AS $$
        BEGIN
            RAISE EXCEPTION 'posted goods receipts are immutable; use a return or reversal';
            RETURN OLD;
        END;
        $$
    """)
    op.execute("""
        CREATE TRIGGER goods_receipts_immutable
        BEFORE UPDATE OR DELETE ON goods_receipts
        FOR EACH ROW EXECUTE FUNCTION arima_reject_posted_goods_receipt_mutation()
    """)
    op.execute("""
        CREATE TRIGGER goods_receipt_lines_immutable
        BEFORE UPDATE OR DELETE ON goods_receipt_lines
        FOR EACH ROW EXECUTE FUNCTION arima_reject_posted_goods_receipt_mutation()
    """)

    op.execute("""
        INSERT INTO permissions (id, code, description) VALUES
        ('70000000-0000-4000-8000-000000000001', 'procurement.suppliers.read', 'Read suppliers'),
        ('70000000-0000-4000-8000-000000000002', 'procurement.suppliers.create', 'Create suppliers'),
        ('70000000-0000-4000-8000-000000000003', 'procurement.purchase_orders.read', 'Read purchase orders'),
        ('70000000-0000-4000-8000-000000000004', 'procurement.purchase_orders.create', 'Create purchase orders'),
        ('70000000-0000-4000-8000-000000000005', 'procurement.purchase_orders.approve', 'Approve purchase orders'),
        ('70000000-0000-4000-8000-000000000006', 'procurement.goods_receipts.read', 'Read goods receipts'),
        ('70000000-0000-4000-8000-000000000007', 'procurement.goods_receipts.post', 'Post goods receipts')
        ON CONFLICT (code) DO NOTHING
    """)


def downgrade():
    op.execute("""
        DELETE FROM permissions WHERE code LIKE 'procurement.%'
    """)
    op.execute("DROP TRIGGER IF EXISTS goods_receipt_lines_immutable ON goods_receipt_lines")
    op.execute("DROP TRIGGER IF EXISTS goods_receipts_immutable ON goods_receipts")
    op.execute("DROP FUNCTION IF EXISTS arima_reject_posted_goods_receipt_mutation()")
    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")
        op.drop_table(table)
    op.drop_constraint("uq_stock_movements_tenant_id", "stock_movements", type_="unique")

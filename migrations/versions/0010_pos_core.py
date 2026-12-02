"""Add tenant-scoped POS registers, sessions, sales, tenders and cash movements."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0010_pos_core"
down_revision = "0009_commerce_treasury"
branch_labels = None
depends_on = None

TABLES = ("pos_registers", "pos_sessions", "pos_sales", "pos_sale_lines", "pos_tenders", "pos_cash_movements")

PERMISSIONS = (
    ("91000000-0000-4000-8000-000000000001", "pos.registers.read", "Read POS registers"),
    ("91000000-0000-4000-8000-000000000002", "pos.registers.create", "Create POS registers"),
    ("91000000-0000-4000-8000-000000000003", "pos.sessions.read", "Read POS sessions"),
    ("91000000-0000-4000-8000-000000000004", "pos.sessions.create", "Open POS sessions"),
    ("91000000-0000-4000-8000-000000000005", "pos.sales.read", "Read POS sales"),
    ("91000000-0000-4000-8000-000000000006", "pos.sales.create", "Create POS sales"),
    ("91000000-0000-4000-8000-000000000007", "pos.tenders.create", "Capture POS tenders"),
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
        "pos_registers",
        sa.Column("branch_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(120), nullable=False),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "branch_id"], ["branches.tenant_id", "branches.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "code", name="uq_pos_registers_code"),
        ),
    )
    _table(
        "pos_sessions",
        sa.Column("register_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("opened_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("opened_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("opening_float", sa.Numeric(20, 4), nullable=False),
        sa.Column("closed_by", postgresql.UUID(as_uuid=True)),
        sa.Column("closed_at", sa.DateTime(timezone=True)),
        sa.Column("closing_cash", sa.Numeric(20, 4)),
        sa.Column("status", sa.String(12), nullable=False, server_default="OPEN"),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "register_id"], ["pos_registers.tenant_id", "pos_registers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "opened_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "closed_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.CheckConstraint("opening_float >= 0 AND (closing_cash IS NULL OR closing_cash >= 0)", name="ck_pos_session_cash"),
            sa.CheckConstraint("(status='OPEN' AND closed_by IS NULL AND closed_at IS NULL AND closing_cash IS NULL) OR (status='CLOSED' AND closed_by IS NOT NULL AND closed_at IS NOT NULL AND closing_cash IS NOT NULL)", name="ck_pos_session_close_state"),
        ),
    )
    op.create_index("uq_pos_one_open_session_per_register", "pos_sessions", ["tenant_id", "register_id"], unique=True, postgresql_where=sa.text("status = 'OPEN'"))

    _table(
        "pos_sales",
        sa.Column("session_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("customer_id", postgresql.UUID(as_uuid=True)),
        sa.Column("sale_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("subtotal", sa.Numeric(20, 4), nullable=False),
        sa.Column("discount_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("tax_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("total_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "session_id"], ["pos_sessions.tenant_id", "pos_sessions.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "customer_id"], ["customers.tenant_id", "customers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "sale_number", name="uq_pos_sales_number"),
            sa.CheckConstraint("subtotal >= 0 AND discount_amount >= 0 AND discount_amount <= subtotal AND tax_amount >= 0 AND total_amount = subtotal - discount_amount + tax_amount", name="ck_pos_sales_totals"),
            sa.CheckConstraint("status IN ('DRAFT','COMPLETED','VOID') AND currency ~ '^[A-Z]{3}$'", name="ck_pos_sales_status_currency"),
        ),
    )
    _table(
        "pos_sale_lines",
        sa.Column("sale_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.Column("discount_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("line_total", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "sale_id"], ["pos_sales.tenant_id", "pos_sales.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "sale_id", "line_number", name="uq_pos_sale_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0 AND unit_price >= 0 AND discount_amount >= 0 AND discount_amount <= quantity * unit_price AND line_total = quantity * unit_price - discount_amount", name="ck_pos_sale_line_amounts"),
        ),
    )
    _table(
        "pos_tenders",
        sa.Column("sale_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("tender_type", sa.String(24), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("reference", sa.String(120)),
        sa.Column("status", sa.String(12), nullable=False, server_default="PENDING"),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "sale_id"], ["pos_sales.tenant_id", "pos_sales.id"], ondelete="RESTRICT"),
            sa.CheckConstraint("tender_type IN ('CASH','CARD','BANK_TRANSFER','MOBILE_PAYMENT','OTHER') AND amount > 0", name="ck_pos_tender_type_amount"),
            sa.CheckConstraint("status IN ('PENDING','ACCEPTED','VOID')", name="ck_pos_tender_status"),
        ),
    )
    _table(
        "pos_cash_movements",
        sa.Column("session_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("movement_type", sa.String(20), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("note", sa.String(255), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "session_id"], ["pos_sessions.tenant_id", "pos_sessions.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.CheckConstraint("movement_type IN ('CASH_IN','CASH_OUT','REFUND') AND amount > 0", name="ck_pos_cash_movement"),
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
    op.execute("DELETE FROM permissions WHERE code LIKE 'pos.%'")
    op.drop_index("uq_pos_one_open_session_per_register", table_name="pos_sessions")
    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.drop_index(f"ix_{table}_tenant", table_name=table)
        op.drop_table(table)

"""Add tenant-scoped inventory cycle counts with approval and posting workflow."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0033_inventory_cycle_counts"
down_revision = "0032_budget_encumbrance"
branch_labels = None
depends_on = None

CYCLE_COUNT_TABLES = (
    "inventory_cycle_counts",
    "inventory_cycle_count_lines",
)

PERMISSIONS = (
    ("71000000-0000-4000-8000-000000000001", "inventory.cycle_counts.read", "Read cycle counts"),
    ("71000000-0000-4000-8000-000000000002", "inventory.cycle_counts.create", "Create cycle counts"),
    ("71000000-0000-4000-8000-000000000003", "inventory.cycle_counts.post", "Post cycle count adjustments"),
    ("71000000-0000-4000-8000-000000000004", "inventory.cycle_counts.approve", "Approve cycle counts"),
    ("71000000-0000-4000-8000-000000000005", "inventory.cycle_counts.reject", "Reject cycle counts"),
)


def _tenant_table(name, *columns, constraints=()):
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
    _tenant_table(
        "inventory_cycle_counts",
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("count_date", sa.Date(), nullable=False),
        sa.Column(
            "count_type",
            sa.String(12),
            nullable=False,
            server_default="BLIND",
        ),
        sa.Column(
            "status",
            sa.String(16),
            nullable=False,
            server_default="SCHEDULED",
        ),
        sa.Column("approved_by", postgresql.UUID(as_uuid=True), nullable=True),
        sa.Column("approved_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column(
            "created_at",
            sa.DateTime(timezone=True),
            nullable=False,
            server_default=sa.func.now(),
        ),
        sa.Column(
            "updated_at",
            sa.DateTime(timezone=True),
            nullable=False,
            server_default=sa.func.now(),
        ),
        constraints=(
            sa.ForeignKeyConstraint(
                ["tenant_id", "warehouse_id"],
                ["warehouses.tenant_id", "warehouses.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "approved_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "created_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "warehouse_id", "count_date",
                name="uq_inventory_cycle_counts_warehouse_date",
            ),
            sa.CheckConstraint(
                "count_type IN ('BLIND','PHYSICAL')",
                name="ck_inventory_cycle_counts_count_type",
            ),
            sa.CheckConstraint(
                "status IN ('SCHEDULED','IN_PROGRESS','COMPLETED','APPROVED','REJECTED')",
                name="ck_inventory_cycle_counts_status",
            ),
        ),
    )
    op.create_index(
        "ix_inventory_cycle_counts_tenant_warehouse",
        "inventory_cycle_counts",
        ["tenant_id", "warehouse_id"],
    )
    op.create_index(
        "ix_inventory_cycle_counts_tenant_status",
        "inventory_cycle_counts",
        ["tenant_id", "status"],
    )

    _tenant_table(
        "inventory_cycle_count_lines",
        sa.Column("cycle_count_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("counted_quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("system_quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("variance_quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("variance_reason", sa.String(255), nullable=False, server_default=""),
        constraints=(
            sa.ForeignKeyConstraint(
                ["tenant_id", "cycle_count_id"],
                ["inventory_cycle_counts.tenant_id", "inventory_cycle_counts.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "item_id"],
                ["inventory_items.tenant_id", "inventory_items.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "cycle_count_id", "line_number",
                name="uq_inventory_cycle_count_lines_number",
            ),
            sa.CheckConstraint(
                "counted_quantity >= 0",
                name="ck_inventory_cycle_count_lines_counted_quantity",
            ),
            sa.CheckConstraint(
                "system_quantity >= 0",
                name="ck_inventory_cycle_count_lines_system_quantity",
            ),
        ),
    )
    op.create_index(
        "ix_inventory_cycle_count_lines_tenant_cycle",
        "inventory_cycle_count_lines",
        ["tenant_id", "cycle_count_id"],
    )

    for table in CYCLE_COUNT_TABLES:
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(
            f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (
                tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            WITH CHECK (
                tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            """
        )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('71000000-0000-4000-8000-000000000001', 'inventory.cycle_counts.read', 'Read cycle counts'),
        ('71000000-0000-4000-8000-000000000002', 'inventory.cycle_counts.create', 'Create cycle counts'),
        ('71000000-0000-4000-8000-000000000003', 'inventory.cycle_counts.post', 'Post cycle count adjustments'),
        ('71000000-0000-4000-8000-000000000004', 'inventory.cycle_counts.approve', 'Approve cycle counts'),
        ('71000000-0000-4000-8000-000000000005', 'inventory.cycle_counts.reject', 'Reject cycle counts')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        """
        DELETE FROM permissions
        WHERE code IN (
            'inventory.cycle_counts.read',
            'inventory.cycle_counts.create',
            'inventory.cycle_counts.post',
            'inventory.cycle_counts.approve',
            'inventory.cycle_counts.reject'
        )
        """
    )

    for table in reversed(CYCLE_COUNT_TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")

    op.drop_index(
        "ix_inventory_cycle_count_lines_tenant_cycle",
        table_name="inventory_cycle_count_lines",
    )
    op.drop_table("inventory_cycle_count_lines")
    op.drop_index(
        "ix_inventory_cycle_counts_tenant_status",
        table_name="inventory_cycle_counts",
    )
    op.drop_index(
        "ix_inventory_cycle_counts_tenant_warehouse",
        table_name="inventory_cycle_counts",
    )
    op.drop_table("inventory_cycle_counts")

"""Add tenant-scoped people, manufacturing and transactional integration foundations."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0016_people_manufacturing_outbox"
down_revision = "0015_invoice_source_integrity"
branch_labels = None
depends_on = None

PERMISSIONS = (
    ("90000000-0000-4000-8000-000000000001", "people.employees.read", "Read employees"),
    ("90000000-0000-4000-8000-000000000002", "people.employees.create", "Create employees"),
    ("90000000-0000-4000-8000-000000000003", "people.attendance.read", "Read attendance"),
    ("90000000-0000-4000-8000-000000000004", "people.attendance.create", "Record attendance"),
    ("90000000-0000-4000-8000-000000000005", "manufacturing.boms.read", "Read bills of material"),
    ("90000000-0000-4000-8000-000000000006", "manufacturing.boms.create", "Create bills of material"),
    ("90000000-0000-4000-8000-000000000007", "manufacturing.work_orders.read", "Read work orders"),
    ("90000000-0000-4000-8000-000000000008", "manufacturing.work_orders.create", "Create work orders"),
    ("90000000-0000-4000-8000-000000000009", "integrations.outbox.read", "Read integration outbox"),
    ("90000000-0000-4000-8000-000000000010", "manufacturing.work_orders.release", "Release work orders"),
    ("90000000-0000-4000-8000-000000000011", "manufacturing.boms.activate", "Activate bills of material"),
)

TENANT_TABLES = ("employees", "attendance_entries", "bills_of_material", "bill_of_material_lines", "work_orders", "integration_outbox")

def upgrade():
    op.create_table(
        "employees",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("employee_number", sa.String(40), nullable=False),
        sa.Column("first_name", sa.String(100), nullable=False),
        sa.Column("last_name", sa.String(100), nullable=False, server_default=""),
        sa.Column("email", sa.String(320)),
        sa.Column("phone", sa.String(40)),
        sa.Column("department", sa.String(100)),
        sa.Column("job_title", sa.String(120)),
        sa.Column("employment_status", sa.String(16), nullable=False, server_default="ACTIVE"),
        sa.Column("hire_date", sa.Date(), nullable=False),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_employees_tenant_id"),
        sa.UniqueConstraint("tenant_id", "employee_number", name="uq_employees_number"),
        sa.CheckConstraint("employment_status IN ('ACTIVE','ON_LEAVE','SUSPENDED','TERMINATED')", name="ck_employees_status"),
    )
    op.create_index("ix_employees_tenant_status_name", "employees", ["tenant_id", "employment_status", "last_name", "first_name"])

    op.create_table(
        "attendance_entries",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("employee_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("work_date", sa.Date(), nullable=False),
        sa.Column("clock_in_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("clock_out_at", sa.DateTime(timezone=True)),
        sa.Column("note", sa.String(500), nullable=False, server_default=""),
        sa.Column("recorded_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id", "employee_id"], ["employees.tenant_id", "employees.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "recorded_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_attendance_tenant_id"),
        sa.UniqueConstraint("tenant_id", "employee_id", "work_date", name="uq_attendance_employee_date"),
        sa.CheckConstraint("clock_out_at IS NULL OR clock_out_at >= clock_in_at", name="ck_attendance_time_order"),
    )
    op.create_index("ix_attendance_tenant_date", "attendance_entries", ["tenant_id", "work_date"])

    op.create_table(
        "bills_of_material",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("code", sa.String(48), nullable=False),
        sa.Column("name", sa.String(180), nullable=False),
        sa.Column("output_item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("output_quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id", "output_item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_bom_tenant_id"),
        sa.UniqueConstraint("tenant_id", "code", name="uq_bom_code"),
        sa.CheckConstraint("output_quantity > 0", name="ck_bom_output_quantity"),
        sa.CheckConstraint("status IN ('DRAFT','ACTIVE','RETIRED')", name="ck_bom_status"),
    )
    op.create_table(
        "bill_of_material_lines",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("bom_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("component_item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("scrap_percent", sa.Numeric(7, 4), nullable=False, server_default="0"),
        sa.ForeignKeyConstraint(["tenant_id", "bom_id"], ["bills_of_material.tenant_id", "bills_of_material.id"], ondelete="CASCADE"),
        sa.ForeignKeyConstraint(["tenant_id", "component_item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "bom_id", "line_number", name="uq_bom_line_number"),
        sa.CheckConstraint("quantity > 0", name="ck_bom_line_quantity"),
        sa.CheckConstraint("scrap_percent >= 0 AND scrap_percent <= 100", name="ck_bom_scrap_percent"),
    )

    op.create_table(
        "work_orders",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("order_number", sa.String(48), nullable=False),
        sa.Column("bom_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("output_item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("planned_quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("completed_quantity", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("status", sa.String(16), nullable=False, server_default="PLANNED"),
        sa.Column("planned_start", sa.Date()),
        sa.Column("planned_end", sa.Date()),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id", "bom_id"], ["bills_of_material.tenant_id", "bills_of_material.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "output_item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_work_orders_tenant_id"),
        sa.UniqueConstraint("tenant_id", "order_number", name="uq_work_orders_number"),
        sa.CheckConstraint("planned_quantity > 0 AND completed_quantity >= 0 AND completed_quantity <= planned_quantity", name="ck_work_order_quantities"),
        sa.CheckConstraint("status IN ('PLANNED','RELEASED','IN_PROGRESS','COMPLETED','CANCELLED')", name="ck_work_order_status"),
        sa.CheckConstraint("planned_end IS NULL OR planned_start IS NULL OR planned_end >= planned_start", name="ck_work_order_dates"),
    )
    op.create_index("ix_work_orders_tenant_status_date", "work_orders", ["tenant_id", "status", "planned_start"])

    op.create_table(
        "integration_outbox",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("event_type", sa.String(160), nullable=False),
        sa.Column("aggregate_type", sa.String(120), nullable=False),
        sa.Column("aggregate_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("payload", postgresql.JSONB(astext_type=sa.Text()), nullable=False),
        sa.Column("occurred_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("available_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("published_at", sa.DateTime(timezone=True)),
        sa.Column("attempts", sa.Integer(), nullable=False, server_default="0"),
        sa.Column("last_error", sa.String(1000)),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_outbox_tenant_id"),
        sa.CheckConstraint("attempts >= 0", name="ck_outbox_attempts"),
    )
    op.create_index("ix_outbox_pending", "integration_outbox", ["available_at", "occurred_at"], postgresql_where=sa.text("published_at IS NULL"))

    for table in TENANT_TABLES:
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """)

    op.execute("INSERT INTO permissions (id, code, description) VALUES " + ",".join(
        f"('{permission_id}', '{code}', '{description}')" for permission_id, code, description in PERMISSIONS
    ) + " ON CONFLICT (code) DO NOTHING")


def downgrade():
    for table in reversed(TENANT_TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")
    op.execute("""DELETE FROM permissions WHERE code IN (
        'people.employees.read','people.employees.create','people.attendance.read','people.attendance.create',
        'manufacturing.boms.read','manufacturing.boms.create','manufacturing.boms.activate',
        'manufacturing.work_orders.read','manufacturing.work_orders.create','manufacturing.work_orders.release',
        'integrations.outbox.read'
    )""")
    op.drop_index("ix_outbox_pending", table_name="integration_outbox")
    op.drop_table("integration_outbox")
    op.drop_index("ix_work_orders_tenant_status_date", table_name="work_orders")
    op.drop_table("work_orders")
    op.drop_table("bill_of_material_lines")
    op.drop_table("bills_of_material")
    op.drop_index("ix_attendance_tenant_date", table_name="attendance_entries")
    op.drop_table("attendance_entries")
    op.drop_index("ix_employees_tenant_status_name", table_name="employees")
    op.drop_table("employees")

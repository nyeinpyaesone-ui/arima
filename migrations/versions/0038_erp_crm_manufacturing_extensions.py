"""Add tenant-scoped departments, CRM pipeline entities and manufacturing execution records."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0038_erp_crm_manufacturing_extensions"
down_revision = "0037_ap_hold_segregation"
branch_labels = None
depends_on = None

TABLES = (
    "departments",
    "crm_leads",
    "crm_contacts",
    "crm_opportunities",
    "crm_campaigns",
    "production_runs",
    "machine_status_events",
)

PERMISSIONS = (
    ("97000000-0000-4000-8000-000000000001", "people.departments.read", "Read departments"),
    ("97000000-0000-4000-8000-000000000002", "people.departments.create", "Create departments"),
    ("97000000-0000-4000-8000-000000000003", "crm.leads.read", "Read CRM leads"),
    ("97000000-0000-4000-8000-000000000004", "crm.leads.create", "Create CRM leads"),
    ("97000000-0000-4000-8000-000000000005", "crm.contacts.read", "Read CRM contacts"),
    ("97000000-0000-4000-8000-000000000006", "crm.contacts.create", "Create CRM contacts"),
    ("97000000-0000-4000-8000-000000000007", "crm.opportunities.read", "Read CRM opportunities"),
    ("97000000-0000-4000-8000-000000000008", "crm.opportunities.create", "Create CRM opportunities"),
    ("97000000-0000-4000-8000-000000000009", "crm.campaigns.read", "Read CRM campaigns"),
    ("97000000-0000-4000-8000-000000000010", "crm.campaigns.create", "Create CRM campaigns"),
    ("97000000-0000-4000-8000-000000000011", "manufacturing.production_runs.read", "Read production runs"),
    ("97000000-0000-4000-8000-000000000012", "manufacturing.production_runs.create", "Record production runs"),
    ("97000000-0000-4000-8000-000000000013", "manufacturing.machine_status.read", "Read machine status history"),
    ("97000000-0000-4000-8000-000000000014", "manufacturing.machine_status.write", "Record machine status"),
)


def _enable_tenant_rls(table: str) -> None:
    op.execute(f"ALTER TABLE public.{table} ENABLE ROW LEVEL SECURITY")
    op.execute(f"ALTER TABLE public.{table} FORCE ROW LEVEL SECURITY")
    op.execute(
        f"""
        CREATE POLICY tenant_scope_{table} ON public.{table}
        USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """
    )


def upgrade():
    op.create_table(
        "departments",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("name", sa.String(100), nullable=False),
        sa.Column("description", sa.String(500), nullable=False, server_default=""),
        sa.Column("parent_department_id", postgresql.UUID(as_uuid=True)),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "parent_department_id"],
            ["departments.tenant_id", "departments.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_departments_tenant_id"),
        sa.UniqueConstraint("tenant_id", "name", name="uq_departments_name"),
        sa.CheckConstraint("char_length(btrim(name)) BETWEEN 1 AND 100", name="ck_departments_name"),
        sa.CheckConstraint("parent_department_id IS NULL OR parent_department_id <> id", name="ck_departments_parent"),
    )
    op.create_index("ix_departments_tenant_parent", "departments", ["tenant_id", "parent_department_id"])

    op.create_table(
        "crm_leads",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("first_name", sa.String(100), nullable=False),
        sa.Column("last_name", sa.String(100), nullable=False, server_default=""),
        sa.Column("email", sa.String(320)),
        sa.Column("phone", sa.String(40)),
        sa.Column("company", sa.String(180)),
        sa.Column("source", sa.String(60)),
        sa.Column("status", sa.String(20), nullable=False, server_default="NEW"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_crm_leads_tenant_id"),
        sa.CheckConstraint("char_length(btrim(first_name)) BETWEEN 1 AND 100", name="ck_crm_leads_first_name"),
        sa.CheckConstraint("char_length(last_name) <= 100", name="ck_crm_leads_last_name"),
        sa.CheckConstraint(
            "status IN ('NEW','CONTACTED','QUALIFIED','CONVERTED','DISQUALIFIED')",
            name="ck_crm_leads_status",
        ),
    )
    op.create_index("ix_crm_leads_tenant_status_created", "crm_leads", ["tenant_id", "status", "created_at"])

    op.create_table(
        "crm_contacts",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("first_name", sa.String(100), nullable=False),
        sa.Column("last_name", sa.String(100), nullable=False, server_default=""),
        sa.Column("email", sa.String(320)),
        sa.Column("phone", sa.String(40)),
        sa.Column("company", sa.String(180)),
        sa.Column("job_title", sa.String(120)),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_crm_contacts_tenant_id"),
        sa.CheckConstraint("char_length(btrim(first_name)) BETWEEN 1 AND 100", name="ck_crm_contacts_first_name"),
        sa.CheckConstraint("char_length(last_name) <= 100", name="ck_crm_contacts_last_name"),
    )
    op.create_index("ix_crm_contacts_tenant_name", "crm_contacts", ["tenant_id", "last_name", "first_name"])

    op.create_table(
        "crm_opportunities",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("name", sa.String(180), nullable=False),
        sa.Column("description", sa.String(1000)),
        sa.Column("estimated_value", sa.Numeric(20, 4), nullable=False),
        sa.Column("probability", sa.Integer(), nullable=False),
        sa.Column("expected_close_date", sa.Date(), nullable=False),
        sa.Column("stage", sa.String(24), nullable=False, server_default="PROSPECTING"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_crm_opportunities_tenant_id"),
        sa.CheckConstraint("char_length(btrim(name)) BETWEEN 1 AND 180", name="ck_crm_opportunities_name"),
        sa.CheckConstraint("estimated_value > 0", name="ck_crm_opportunities_value"),
        sa.CheckConstraint("probability BETWEEN 0 AND 100", name="ck_crm_opportunities_probability"),
        sa.CheckConstraint(
            "stage IN ('PROSPECTING','QUALIFICATION','PROPOSAL','NEGOTIATION','CLOSED_WON','CLOSED_LOST')",
            name="ck_crm_opportunities_stage",
        ),
    )
    op.create_index(
        "ix_crm_opportunities_tenant_stage_close",
        "crm_opportunities",
        ["tenant_id", "stage", "expected_close_date"],
    )

    op.create_table(
        "crm_campaigns",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("name", sa.String(180), nullable=False),
        sa.Column("description", sa.String(1000)),
        sa.Column("start_date", sa.Date(), nullable=False),
        sa.Column("end_date", sa.Date(), nullable=False),
        sa.Column("budget", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_crm_campaigns_tenant_id"),
        sa.CheckConstraint("char_length(btrim(name)) BETWEEN 1 AND 180", name="ck_crm_campaigns_name"),
        sa.CheckConstraint("budget >= 0", name="ck_crm_campaigns_budget"),
        sa.CheckConstraint("end_date >= start_date", name="ck_crm_campaigns_dates"),
        sa.CheckConstraint("status IN ('DRAFT','ACTIVE','COMPLETED','CANCELLED')", name="ck_crm_campaigns_status"),
    )
    op.create_index("ix_crm_campaigns_tenant_status_start", "crm_campaigns", ["tenant_id", "status", "start_date"])

    op.create_table(
        "production_runs",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("work_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("start_time", sa.DateTime(timezone=True), nullable=False),
        sa.Column("end_time", sa.DateTime(timezone=True)),
        sa.Column("actual_quantity", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("scrap_quantity", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("notes", sa.String(1000), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "work_order_id"],
            ["work_orders.tenant_id", "work_orders.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_production_runs_tenant_id"),
        sa.CheckConstraint("actual_quantity >= 0", name="ck_production_runs_actual_quantity"),
        sa.CheckConstraint("scrap_quantity >= 0", name="ck_production_runs_scrap_quantity"),
        sa.CheckConstraint("end_time IS NULL OR end_time >= start_time", name="ck_production_runs_time_order"),
    )
    op.create_index(
        "ix_production_runs_tenant_work_order_start",
        "production_runs",
        ["tenant_id", "work_order_id", "start_time"],
    )

    op.create_table(
        "machine_status_events",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("machine_id", sa.String(64), nullable=False),
        sa.Column("status", sa.String(24), nullable=False),
        sa.Column("note", sa.String(500), nullable=False, server_default=""),
        sa.Column("recorded_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("recorded_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "recorded_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_machine_status_events_tenant_id"),
        sa.CheckConstraint("char_length(btrim(machine_id)) BETWEEN 1 AND 64", name="ck_machine_status_machine_id"),
        sa.CheckConstraint(
            "status IN ('RUNNING','IDLE','MAINTENANCE','OFFLINE','FAULT')",
            name="ck_machine_status_status",
        ),
    )
    op.create_index(
        "ix_machine_status_events_tenant_machine_recorded",
        "machine_status_events",
        ["tenant_id", "machine_id", "recorded_at"],
    )

    for table in TABLES:
        _enable_tenant_rls(table)

    op.execute(
        "INSERT INTO permissions (id, code, description) VALUES "
        + ", ".join(
            f"('{permission_id}', '{code}', '{description}')"
            for permission_id, code, description in PERMISSIONS
        )
        + " ON CONFLICT (code) DO NOTHING"
    )


def downgrade():
    codes = ", ".join(f"'{code}'" for _, code, _ in PERMISSIONS)
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        f"(SELECT id FROM permissions WHERE code IN ({codes}))"
    )
    op.execute(f"DELETE FROM permissions WHERE code IN ({codes})")

    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON public.{table}")
        op.execute(f"ALTER TABLE public.{table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE public.{table} DISABLE ROW LEVEL SECURITY")

    op.drop_index("ix_machine_status_events_tenant_machine_recorded", table_name="machine_status_events")
    op.drop_table("machine_status_events")
    op.drop_index("ix_production_runs_tenant_work_order_start", table_name="production_runs")
    op.drop_table("production_runs")
    op.drop_index("ix_crm_campaigns_tenant_status_start", table_name="crm_campaigns")
    op.drop_table("crm_campaigns")
    op.drop_index("ix_crm_opportunities_tenant_stage_close", table_name="crm_opportunities")
    op.drop_table("crm_opportunities")
    op.drop_index("ix_crm_contacts_tenant_name", table_name="crm_contacts")
    op.drop_table("crm_contacts")
    op.drop_index("ix_crm_leads_tenant_status_created", table_name="crm_leads")
    op.drop_table("crm_leads")
    op.drop_index("ix_departments_tenant_parent", table_name="departments")
    op.drop_table("departments")

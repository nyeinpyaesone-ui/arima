# Add employee directory table and RLS policies.

revision = "0036_employee_directory"
down_revision = "0035_ap_payment_controls"
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.create_table(
        "employees",
        sa.Column(
            "id",
            sa.UUID(),
            primary_key=True,
            server_default=sa.text("gen_random_uuid()"),
        ),
        sa.Column("tenant_id", sa.UUID(), sa.ForeignKey("tenants.id"), nullable=False),
        sa.Column("user_id", sa.UUID(), sa.ForeignKey("users.id"), nullable=True),
        sa.Column("first_name", sa.String(100), nullable=False),
        sa.Column("last_name", sa.String(100), nullable=False),
        sa.Column("email", sa.String(160), nullable=True),
        sa.Column("phone", sa.String(30), nullable=True),
        sa.Column("hire_date", sa.Date(), nullable=True),
        sa.Column("job_title", sa.String(100), nullable=True),
        sa.Column("department", sa.String(80), nullable=True),
        sa.Column("status", sa.String(20), nullable=True, server_default="active"),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), onupdate=sa.text("now()"), nullable=False),
    )
    op.create_index(
        "ix_employees_tenant_status",
        "employees",
        ["tenant_id", "status"],
    )
    op.create_index(
        "ix_employees_tenant_email",
        "employees",
        ["tenant_id", "email"],
        unique=True,
    )

    # Row Level Security
    op.execute("ALTER TABLE public.employees ENABLE ROW LEVEL SECURITY;")

    # RLS policy: employees are visible only to their tenant
    op.execute("""
        CREATE POLICY "employees_tenant_select"
        ON public.employees
        FOR SELECT
        USING (tenant_id = current_setting('app.tenant_id')::uuid);
    """)

    # RLS policy: insert with tenant context
    op.execute("""
        CREATE POLICY "employees_tenant_insert"
        ON public.employees
        FOR INSERT
        WITH CHECK (tenant_id = current_setting('app.tenant_id')::uuid);
    """)

    # RLS policy: update with tenant context
    op.execute("""
        CREATE POLICY "employees_tenant_update"
        ON public.employees
        FOR UPDATE
        USING (tenant_id = current_setting('app.tenant_id')::uuid);
    """)

    # RLS policy: delete (soft delete via status change only)
    op.execute("""
        CREATE POLICY "employees_tenant_delete"
        ON public.employees
        FOR DELETE
        USING (false);  -- Hard delete disallowed; use status = 'archived' instead
    """)


def downgrade() -> None:
    op.execute("DROP POLICY IF EXISTS employees_tenant_delete ON public.employees;")
    op.execute("DROP POLICY IF EXISTS employees_tenant_update ON public.employees;")
    op.execute("DROP POLICY IF EXISTS employees_tenant_insert ON public.employees;")
    op.execute("DROP POLICY IF EXISTS employees_tenant_select ON public.employees;")
    op.execute("ALTER TABLE public.employees DISABLE ROW LEVEL SECURITY;")
    op.drop_index("ix_employees_tenant_email", table_name="employees")
    op.drop_index("ix_employees_tenant_status", table_name="employees")
    op.drop_table("employees")

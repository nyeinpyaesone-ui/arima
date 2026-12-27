"""Add tenant-scoped budget and encumbrance control tables."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0032_budget_encumbrance"
down_revision = "0031_ar_collections"
branch_labels = None
depends_on = None

BUDGET_TABLES = (
    "budgets",
    "budget_lines",
    "encumbrances",
    "encumbrance_lines",
)

PERMISSIONS = (
    ("72000000-0000-4000-8000-000000000001", "finance.budget.read", "Read budgets"),
    ("72000000-0000-4000-8000-000000000002", "finance.budget.create", "Create budgets"),
    ("72000000-0000-4000-8000-000000000003", "finance.budget.approve", "Approve budgets"),
    ("72000000-0000-4000-8000-000000000004", "finance.budget.lock", "Lock approved budget versions"),
    ("72000000-0000-4000-8000-000000000005", "finance.encumbrance.read", "Read encumbrances"),
    ("72000000-0000-4000-8000-000000000006", "finance.encumbrance.create", "Create encumbrances"),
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
        "budgets",
        sa.Column("budget_number", sa.String(48), nullable=False),
        sa.Column("fiscal_year", sa.Integer(), nullable=False),
        sa.Column(
            "status",
            sa.String(12),
            nullable=False,
            server_default="DRAFT",
        ),
        sa.Column("approved_by", postgresql.UUID(as_uuid=True), nullable=True),
        sa.Column("approved_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("locked_by", postgresql.UUID(as_uuid=True), nullable=True),
        sa.Column("locked_at", sa.DateTime(timezone=True), nullable=True),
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
                ["tenant_id", "approved_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "locked_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "created_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "budget_number",
                name="uq_budgets_tenant_number",
            ),
            sa.UniqueConstraint(
                "tenant_id", "fiscal_year",
                name="uq_budgets_tenant_fiscal_year",
            ),
            sa.CheckConstraint(
                "status IN ('DRAFT','APPROVED','LOCKED','CLOSED')",
                name="ck_budgets_status",
            ),
        ),
    )
    op.create_index("ix_budgets_tenant_fiscal", "budgets", ["tenant_id", "fiscal_year"])
    op.create_index("ix_budgets_tenant_status", "budgets", ["tenant_id", "status"])

    _tenant_table(
        "budget_lines",
        sa.Column("budget_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("account_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column(
            "encumbered_amount",
            sa.Numeric(20, 4),
            nullable=False,
            server_default="0",
        ),
        constraints=(
            sa.ForeignKeyConstraint(
                ["tenant_id", "budget_id"],
                ["budgets.tenant_id", "budgets.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "account_id"],
                ["accounts.tenant_id", "accounts.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "budget_id", "line_number",
                name="uq_budget_lines_number",
            ),
            sa.CheckConstraint(
                "amount >= 0",
                name="ck_budget_lines_amount",
            ),
            sa.CheckConstraint(
                "encumbered_amount >= 0",
                name="ck_budget_lines_encumbered",
            ),
            sa.CheckConstraint(
                "encumbered_amount <= amount",
                name="ck_budget_lines_encumbered_lte_amount",
            ),
        ),
    )
    op.create_index(
        "ix_budget_lines_tenant_budget",
        "budget_lines",
        ["tenant_id", "budget_id"],
    )

    _tenant_table(
        "encumbrances",
        sa.Column("encumbrance_number", sa.String(48), nullable=False),
        sa.Column("budget_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column(
            "status",
            sa.String(12),
            nullable=False,
            server_default="ACTIVE",
        ),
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
                ["tenant_id", "budget_id"],
                ["budgets.tenant_id", "budgets.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "created_by"],
                ["users.tenant_id", "users.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "encumbrance_number",
                name="uq_encumbrances_tenant_number",
            ),
            sa.CheckConstraint(
                "status IN ('ACTIVE','RELEASED','CLOSED')",
                name="ck_encumbrances_status",
            ),
        ),
    )
    op.create_index(
        "ix_encumbrances_tenant_budget",
        "encumbrances",
        ["tenant_id", "budget_id"],
    )
    op.create_index(
        "ix_encumbrances_tenant_status",
        "encumbrances",
        ["tenant_id", "status"],
    )

    _tenant_table(
        "encumbrance_lines",
        sa.Column("encumbrance_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("budget_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("released_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        constraints=(
            sa.ForeignKeyConstraint(
                ["tenant_id", "encumbrance_id"],
                ["encumbrances.tenant_id", "encumbrances.id"],
                ondelete="RESTRICT",
            ),
            sa.ForeignKeyConstraint(
                ["tenant_id", "budget_line_id"],
                ["budget_lines.tenant_id", "budget_lines.id"],
                ondelete="RESTRICT",
            ),
            sa.UniqueConstraint(
                "tenant_id", "encumbrance_id", "line_number",
                name="uq_encumbrance_lines_number",
            ),
            sa.CheckConstraint(
                "amount > 0",
                name="ck_encumbrance_lines_amount",
            ),
            sa.CheckConstraint(
                "released_amount >= 0",
                name="ck_encumbrance_lines_released",
            ),
            sa.CheckConstraint(
                "released_amount <= amount",
                name="ck_encumbrance_lines_released_lte_amount",
            ),
        ),
    )
    op.create_index(
        "ix_encumbrance_lines_tenant_encumbrance",
        "encumbrance_lines",
        ["tenant_id", "encumbrance_id"],
    )

    for table in BUDGET_TABLES:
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
        ('72000000-0000-4000-8000-000000000001', 'finance.budget.read', 'Read budgets'),
        ('72000000-0000-4000-8000-000000000002', 'finance.budget.create', 'Create budgets'),
        ('72000000-0000-4000-8000-000000000003', 'finance.budget.approve', 'Approve budgets'),
        ('72000000-0000-4000-8000-000000000004', 'finance.budget.lock', 'Lock approved budget versions'),
        ('72000000-0000-4000-8000-000000000005', 'finance.encumbrance.read', 'Read encumbrances'),
        ('72000000-0000-4000-8000-000000000006', 'finance.encumbrance.create', 'Create encumbrances')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        """
        DELETE FROM permissions
        WHERE code IN (
            'finance.budget.read',
            'finance.budget.create',
            'finance.budget.approve',
            'finance.budget.lock',
            'finance.encumbrance.read',
            'finance.encumbrance.create'
        )
        """
    )

    for table in reversed(BUDGET_TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")

    op.drop_index(
        "ix_encumbrance_lines_tenant_encumbrance",
        table_name="encumbrance_lines",
    )
    op.drop_table("encumbrance_lines")
    op.drop_index("ix_encumbrances_tenant_status", table_name="encumbrances")
    op.drop_index("ix_encumbrances_tenant_budget", table_name="encumbrances")
    op.drop_table("encumbrances")
    op.drop_index("ix_budget_lines_tenant_budget", table_name="budget_lines")
    op.drop_table("budget_lines")
    op.drop_index("ix_budgets_tenant_status", table_name="budgets")
    op.drop_index("ix_budgets_tenant_fiscal", table_name="budgets")
    op.drop_table("budgets")

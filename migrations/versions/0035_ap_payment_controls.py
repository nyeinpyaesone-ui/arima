"""Add AP payment controls: approval rules, payment approvals, holds and vendor bank-detail verification.

Revision ID: 0035_ap_payment_controls
Revises: 0034_budget_cycle_mediators
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0035_ap_payment_controls"
down_revision = "0034_budget_cycle_mediators"
branch_labels = None
depends_on = None

TABLES = ("ap_payment_approval_rules", "ap_payment_approvals", "ap_vendor_bank_detail_changes")


def upgrade():
    op.create_table(
        "ap_payment_approval_rules",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("min_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("max_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("requires_dual_approval", sa.Boolean(), nullable=False, server_default=sa.false()),
        sa.Column("auto_approve", sa.Boolean(), nullable=False, server_default=sa.false()),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_ap_payment_approval_rules_tenant_id"),
        sa.UniqueConstraint("tenant_id", "min_amount", "max_amount", name="uq_ap_payment_approval_rules_tenant_range"),
        sa.CheckConstraint("min_amount >= 0", name="ck_ap_payment_approval_rules_min_amount"),
        sa.CheckConstraint("min_amount <= max_amount", name="ck_ap_payment_approval_rules_range"),
    )
    op.create_index(
        "ix_ap_payment_approval_rules_tenant_active",
        "ap_payment_approval_rules",
        ["tenant_id", "is_active", "min_amount"],
    )

    op.create_table(
        "ap_payment_approvals",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("payment_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("approver_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("decision", sa.String(16), nullable=False),
        sa.Column("comment", sa.String(1000), nullable=False, server_default=""),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "payment_id"],
            ["supplier_payments.tenant_id", "supplier_payments.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "approver_id"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_ap_payment_approvals_tenant_id"),
        sa.UniqueConstraint("tenant_id", "payment_id", "approver_id", "decision",
                            name="uq_ap_payment_approvals_payment_approver_decision"),
        sa.CheckConstraint("decision IN ('APPROVED','REJECTED')", name="ck_ap_payment_approvals_decision"),
    )
    op.create_index(
        "ix_ap_payment_approvals_tenant_payment",
        "ap_payment_approvals",
        ["tenant_id", "payment_id"],
    )
    op.create_index(
        "ix_ap_payment_approvals_tenant_approver",
        "ap_payment_approvals",
        ["tenant_id", "approver_id"],
    )

    # Approval control columns on supplier_payments.
    op.add_column("supplier_payments", sa.Column("approval_status", sa.String(16), nullable=False, server_default="PENDING"))
    op.add_column("supplier_payments", sa.Column("approved_by", postgresql.UUID(as_uuid=True)))
    op.add_column("supplier_payments", sa.Column("approved_at", sa.DateTime(timezone=True)))
    op.add_column("supplier_payments", sa.Column("hold_reason", sa.String(1000)))
    op.create_check_constraint(
        "ck_supplier_payments_approval_status",
        "supplier_payments",
        "approval_status IN ('PENDING','APPROVED','REJECTED','HELD')",
    )
    op.create_foreign_key(
        "fk_supplier_payments_approved_by_tenant",
        "supplier_payments",
        "users",
        ["tenant_id", "approved_by"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_index(
        "ix_supplier_payments_tenant_approval_status",
        "supplier_payments",
        ["tenant_id", "approval_status"],
    )

    op.create_table(
        "ap_vendor_bank_detail_changes",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("supplier_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("bank_account_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="PENDING"),
        sa.Column("verified_by", postgresql.UUID(as_uuid=True)),
        sa.Column("verified_at", sa.DateTime(timezone=True)),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "supplier_id"],
            ["suppliers.tenant_id", "suppliers.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "bank_account_id"],
            ["bank_accounts.tenant_id", "bank_accounts.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "verified_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_ap_vendor_bank_detail_changes_tenant_id"),
        sa.CheckConstraint("status IN ('PENDING','VERIFIED','REJECTED')", name="ck_ap_vendor_bank_detail_changes_status"),
    )
    # One pending vendor bank-detail change per supplier (partial unique index).
    op.create_index(
        "uq_ap_vendor_bank_detail_changes_tenant_supplier_pending",
        "ap_vendor_bank_detail_changes",
        ["tenant_id", "supplier_id"],
        unique=True,
        postgresql_where=sa.text("status = 'PENDING'"),
    )
    op.create_index(
        "ix_ap_vendor_bank_detail_changes_tenant_status",
        "ap_vendor_bank_detail_changes",
        ["tenant_id", "status"],
    )
    op.create_index(
        "ix_ap_vendor_bank_detail_changes_tenant_supplier",
        "ap_vendor_bank_detail_changes",
        ["tenant_id", "supplier_id"],
    )

    for table in TABLES:
        op.execute(f"ALTER TABLE public.{table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE public.{table} FORCE ROW LEVEL SECURITY")
        op.execute(
            f"""
            CREATE POLICY tenant_scope_{table} ON public.{table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            """
        )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
          ('96000000-0000-4000-8000-000000000001',
           'finance.supplier_payments.approve',
           'Approve or reject supplier payments before posting'),
          ('96000000-0000-4000-8000-000000000002',
           'finance.supplier_payments.hold',
           'Place or release a hold on a supplier payment'),
          ('96000000-0000-4000-8000-000000000003',
           'finance.ap.approval_rules.configure',
           'Configure AP payment approval rules and thresholds'),
          ('96000000-0000-4000-8000-000000000004',
           'finance.ap.bank_details.verify',
           'Verify or reject vendor bank-detail changes')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code LIKE 'finance.supplier_payments.approve' "
        "OR code LIKE 'finance.supplier_payments.hold' "
        "OR code LIKE 'finance.ap.approval_rules.configure' "
        "OR code LIKE 'finance.ap.bank_details.verify')"
    )
    op.execute("DELETE FROM permissions WHERE code LIKE 'finance.supplier_payments.approve' "
               "OR code LIKE 'finance.supplier_payments.hold' "
               "OR code LIKE 'finance.ap.approval_rules.configure' "
               "OR code LIKE 'finance.ap.bank_details.verify'")

    op.execute("DROP INDEX IF EXISTS uq_ap_vendor_bank_detail_changes_tenant_supplier_pending")
    op.execute("DROP INDEX IF EXISTS ix_ap_vendor_bank_detail_changes_tenant_supplier")
    op.execute("DROP INDEX IF EXISTS ix_ap_vendor_bank_detail_changes_tenant_status")
    op.execute("DROP TABLE IF EXISTS public.ap_vendor_bank_detail_changes")

    op.execute("DROP INDEX IF EXISTS ix_supplier_payments_tenant_approval_status")
    op.execute("ALTER TABLE supplier_payments DROP CONSTRAINT IF EXISTS fk_supplier_payments_approved_by_tenant")
    op.execute("ALTER TABLE supplier_payments DROP CONSTRAINT IF EXISTS ck_supplier_payments_approval_status")
    op.execute("ALTER TABLE supplier_payments DROP COLUMN IF EXISTS hold_reason")
    op.execute("ALTER TABLE supplier_payments DROP COLUMN IF EXISTS approved_at")
    op.execute("ALTER TABLE supplier_payments DROP COLUMN IF EXISTS approved_by")
    op.execute("ALTER TABLE supplier_payments DROP COLUMN IF EXISTS approval_status")

    op.execute("DROP INDEX IF EXISTS ix_ap_payment_approvals_tenant_approver")
    op.execute("DROP INDEX IF EXISTS ix_ap_payment_approvals_tenant_payment")
    op.execute("DROP TABLE IF EXISTS public.ap_payment_approvals")

    op.execute("DROP INDEX IF EXISTS ix_ap_payment_approval_rules_tenant_active")
    # Policies and RLS settings belong to their tables: the DROP TABLE calls
    # above remove them atomically. A trailing DROP POLICY ... ON <table>
    # would fail with UndefinedTable because IF EXISTS covers the policy,
    # not the table.
    op.execute("DROP TABLE IF EXISTS public.ap_payment_approval_rules")

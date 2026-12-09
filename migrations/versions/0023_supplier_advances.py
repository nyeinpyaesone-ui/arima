"""Add audited supplier advance requests, payments and invoice applications."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0023_supplier_advances"
down_revision = "0022_merge_supplier_invoice_guards"
branch_labels = None
depends_on = None


def upgrade():
    op.create_table(
        "supplier_advances",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("supplier_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("advance_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(20), nullable=False, server_default="REQUESTED"),
        sa.Column("requested_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("approved_by", postgresql.UUID(as_uuid=True)),
        sa.Column("approved_at", sa.DateTime(timezone=True)),
        sa.Column("bank_account_id", postgresql.UUID(as_uuid=True)),
        sa.Column("advance_account_id", postgresql.UUID(as_uuid=True)),
        sa.Column("paid_on", sa.Date()),
        sa.Column("posted_journal_id", postgresql.UUID(as_uuid=True)),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "supplier_id"], ["suppliers.tenant_id", "suppliers.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "requested_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "approved_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "bank_account_id"], ["bank_accounts.tenant_id", "bank_accounts.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "advance_account_id"], ["accounts.tenant_id", "accounts.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "posted_journal_id"], ["journal_entries.tenant_id", "journal_entries.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_supplier_advances_tenant_id"),
        sa.UniqueConstraint("tenant_id", "advance_number", name="uq_supplier_advances_number"),
        sa.CheckConstraint("amount > 0", name="ck_supplier_advances_amount"),
        sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_supplier_advances_currency"),
        sa.CheckConstraint("status IN ('REQUESTED','APPROVED','PAID','PARTIALLY_APPLIED','FULLY_APPLIED')", name="ck_supplier_advances_status"),
        sa.CheckConstraint(
            "(status IN ('REQUESTED','APPROVED') AND bank_account_id IS NULL AND advance_account_id IS NULL AND paid_on IS NULL AND posted_journal_id IS NULL) OR "
            "(status IN ('PAID','PARTIALLY_APPLIED','FULLY_APPLIED') AND bank_account_id IS NOT NULL AND advance_account_id IS NOT NULL AND paid_on IS NOT NULL AND posted_journal_id IS NOT NULL)",
            name="ck_supplier_advances_payment_fields",
        ),
        sa.CheckConstraint(
            "(status = 'REQUESTED' AND approved_by IS NULL AND approved_at IS NULL) OR "
            "(status <> 'REQUESTED' AND approved_by IS NOT NULL AND approved_at IS NOT NULL)",
            name="ck_supplier_advances_approval_fields",
        ),
    )
    op.create_index("ix_supplier_advances_tenant_supplier_status", "supplier_advances", ["tenant_id", "supplier_id", "status"])

    op.create_table(
        "supplier_advance_allocations",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("advance_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("journal_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "advance_id"], ["supplier_advances.tenant_id", "supplier_advances.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "invoice_id"], ["supplier_invoices.tenant_id", "supplier_invoices.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "journal_id"], ["journal_entries.tenant_id", "journal_entries.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_supplier_advance_allocations_tenant_id"),
        sa.CheckConstraint("amount > 0", name="ck_supplier_advance_allocations_amount"),
    )
    op.create_index("ix_supplier_advance_allocations_tenant_advance", "supplier_advance_allocations", ["tenant_id", "advance_id"])
    op.create_index("ix_supplier_advance_allocations_tenant_invoice", "supplier_advance_allocations", ["tenant_id", "invoice_id"])

    for table in ("supplier_advances", "supplier_advance_allocations"):
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(
            f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            """
        )

    op.execute(
        """
        CREATE FUNCTION public.arima_guard_supplier_advance()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'supplier advance history cannot be deleted';
            END IF;
            IF TG_OP = 'UPDATE' THEN
                IF NOT (
                    (OLD.status = 'REQUESTED' AND NEW.status = 'APPROVED')
                    OR (OLD.status = 'APPROVED' AND NEW.status = 'PAID')
                    OR (OLD.status = 'PAID' AND NEW.status IN ('PARTIALLY_APPLIED','FULLY_APPLIED'))
                    OR (OLD.status = 'PARTIALLY_APPLIED' AND NEW.status IN ('PARTIALLY_APPLIED','FULLY_APPLIED'))
                ) THEN
                    RAISE EXCEPTION 'invalid supplier advance state transition';
                END IF;
                IF OLD.status IN ('PAID','PARTIALLY_APPLIED','FULLY_APPLIED')
                   AND ROW(NEW.tenant_id,NEW.supplier_id,NEW.advance_number,NEW.currency,NEW.amount,
                           NEW.requested_by,NEW.approved_by,NEW.approved_at,NEW.bank_account_id,
                           NEW.advance_account_id,NEW.paid_on,NEW.posted_journal_id)
                       IS DISTINCT FROM
                       ROW(OLD.tenant_id,OLD.supplier_id,OLD.advance_number,OLD.currency,OLD.amount,
                           OLD.requested_by,OLD.approved_by,OLD.approved_at,OLD.bank_account_id,
                           OLD.advance_account_id,OLD.paid_on,OLD.posted_journal_id) THEN
                    RAISE EXCEPTION 'paid supplier advance details are immutable';
                END IF;
            END IF;
            IF NEW.status IN ('PAID','PARTIALLY_APPLIED','FULLY_APPLIED') AND NOT EXISTS (
                SELECT 1 FROM public.journal_entries j
                WHERE j.tenant_id=NEW.tenant_id AND j.id=NEW.posted_journal_id
                  AND j.status='POSTED' AND j.currency=NEW.currency
            ) THEN
                RAISE EXCEPTION 'paid supplier advance requires a posted journal in the same currency';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_supplier_advance_guard
        BEFORE UPDATE OR DELETE ON supplier_advances
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_supplier_advance()
        """
    )
    op.execute(
        """
        CREATE FUNCTION public.arima_guard_supplier_advance_allocation()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            RAISE EXCEPTION 'supplier advance allocations are immutable';
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_supplier_advance_allocation_immutable
        BEFORE UPDATE OR DELETE ON supplier_advance_allocations
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_supplier_advance_allocation()
        """
    )

    permissions = (
        ("90000000-0000-4000-8000-000000000101", "finance.supplier_advances.read", "Read supplier advances"),
        ("90000000-0000-4000-8000-000000000102", "finance.supplier_advances.create", "Request supplier advances"),
        ("90000000-0000-4000-8000-000000000103", "finance.supplier_advances.approve", "Approve supplier advances"),
        ("90000000-0000-4000-8000-000000000104", "finance.supplier_advances.pay", "Pay approved supplier advances"),
        ("90000000-0000-4000-8000-000000000105", "finance.supplier_advances.apply", "Apply supplier advances to invoices"),
    )
    op.execute(
        "INSERT INTO permissions (id,code,description) VALUES "
        + ", ".join(f"('{id}','{code}','{description}')" for id, code, description in permissions)
        + " ON CONFLICT (code) DO NOTHING"
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code LIKE 'finance.supplier_advances.%'")
    op.execute("DROP TRIGGER IF EXISTS trg_supplier_advance_allocation_immutable ON supplier_advance_allocations")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_supplier_advance_allocation()")
    op.execute("DROP TRIGGER IF EXISTS trg_supplier_advance_guard ON supplier_advances")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_supplier_advance()")
    for table in ("supplier_advance_allocations", "supplier_advances"):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
    op.drop_index("ix_supplier_advance_allocations_tenant_invoice", table_name="supplier_advance_allocations")
    op.drop_index("ix_supplier_advance_allocations_tenant_advance", table_name="supplier_advance_allocations")
    op.drop_table("supplier_advance_allocations")
    op.drop_index("ix_supplier_advances_tenant_supplier_status", table_name="supplier_advances")
    op.drop_table("supplier_advances")

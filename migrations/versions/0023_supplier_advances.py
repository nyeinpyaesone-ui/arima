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
        sa.Column("currency", sa.String(3), nullable=False),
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
    op.create_index("ix_supplier_payment_allocations_tenant_invoice", "supplier_payment_allocations", ["tenant_id", "invoice_id"])
    op.create_index("ix_supplier_advances_tenant_requested_by", "supplier_advances", ["tenant_id", "requested_by"])
    op.create_index("ix_supplier_advances_tenant_approved_by", "supplier_advances", ["tenant_id", "approved_by"])
    op.create_index("ix_supplier_advances_tenant_bank_account", "supplier_advances", ["tenant_id", "bank_account_id"])
    op.create_index("ix_supplier_advances_tenant_advance_account", "supplier_advances", ["tenant_id", "advance_account_id"])
    op.create_index("ix_supplier_advances_tenant_journal", "supplier_advances", ["tenant_id", "posted_journal_id"])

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
    op.create_index("ix_supplier_advance_allocations_tenant_journal", "supplier_advance_allocations", ["tenant_id", "journal_id"])
    op.create_index("ix_supplier_advance_allocations_tenant_created_by", "supplier_advance_allocations", ["tenant_id", "created_by"])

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
        DECLARE
            v_bank_currency text;
            v_bank_ledger uuid;
            v_advance_type text;
            v_advance_active boolean;
            v_journal_status text;
            v_journal_currency text;
            v_line_count integer;
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'supplier advance history cannot be deleted';
            END IF;
            IF TG_OP = 'INSERT' THEN
                IF NEW.status <> 'REQUESTED'
                   OR NEW.approved_by IS NOT NULL OR NEW.approved_at IS NOT NULL
                   OR NEW.bank_account_id IS NOT NULL OR NEW.advance_account_id IS NOT NULL
                   OR NEW.paid_on IS NOT NULL OR NEW.posted_journal_id IS NOT NULL THEN
                    RAISE EXCEPTION 'supplier advances must be created as unapproved requests';
                END IF;
                RETURN NEW;
            END IF;
            IF NOT (
                (OLD.status = 'REQUESTED' AND NEW.status = 'APPROVED')
                OR (OLD.status = 'APPROVED' AND NEW.status = 'PAID')
                OR (OLD.status = 'PAID' AND NEW.status IN ('PARTIALLY_APPLIED','FULLY_APPLIED'))
                OR (OLD.status = 'PARTIALLY_APPLIED' AND NEW.status IN ('PARTIALLY_APPLIED','FULLY_APPLIED'))
            ) THEN
                RAISE EXCEPTION 'invalid supplier advance state transition';
            END IF;
            IF OLD.status = 'REQUESTED' AND NEW.status = 'APPROVED' THEN
                IF NEW.approved_by IS NULL OR NEW.approved_at IS NULL
                   OR NEW.approved_by = OLD.requested_by
                   OR ROW(NEW.tenant_id,NEW.supplier_id,NEW.advance_number,NEW.currency,NEW.amount,
                          NEW.requested_by,NEW.created_at)
                      IS DISTINCT FROM
                      ROW(OLD.tenant_id,OLD.supplier_id,OLD.advance_number,OLD.currency,OLD.amount,
                          OLD.requested_by,OLD.created_at) THEN
                    RAISE EXCEPTION 'approval must be by a different user and cannot alter the request';
                END IF;
            ELSIF OLD.status = 'APPROVED' AND NEW.status = 'PAID' THEN
                IF ROW(NEW.tenant_id,NEW.supplier_id,NEW.advance_number,NEW.currency,NEW.amount,
                       NEW.requested_by,NEW.approved_by,NEW.approved_at,NEW.created_at)
                   IS DISTINCT FROM
                   ROW(OLD.tenant_id,OLD.supplier_id,OLD.advance_number,OLD.currency,OLD.amount,
                       OLD.requested_by,OLD.approved_by,OLD.approved_at,OLD.created_at) THEN
                    RAISE EXCEPTION 'payment cannot alter the approved advance request';
                END IF;
            ELSE
                IF ROW(NEW.tenant_id,NEW.supplier_id,NEW.advance_number,NEW.currency,NEW.amount,
                       NEW.requested_by,NEW.approved_by,NEW.approved_at,NEW.bank_account_id,
                       NEW.advance_account_id,NEW.paid_on,NEW.posted_journal_id,NEW.created_at)
                   IS DISTINCT FROM
                   ROW(OLD.tenant_id,OLD.supplier_id,OLD.advance_number,OLD.currency,OLD.amount,
                       OLD.requested_by,OLD.approved_by,OLD.approved_at,OLD.bank_account_id,
                       OLD.advance_account_id,OLD.paid_on,OLD.posted_journal_id,OLD.created_at) THEN
                    RAISE EXCEPTION 'paid supplier advance details are immutable';
                END IF;
            END IF;
            IF NEW.status IN ('PAID','PARTIALLY_APPLIED','FULLY_APPLIED') THEN
                SELECT ba.currency,ba.ledger_account_id
                  INTO v_bank_currency,v_bank_ledger
                  FROM public.bank_accounts ba
                 WHERE ba.tenant_id=NEW.tenant_id AND ba.id=NEW.bank_account_id AND ba.is_active=true;
                IF NOT FOUND OR v_bank_currency <> NEW.currency OR v_bank_ledger IS NULL OR v_bank_ledger=NEW.advance_account_id THEN
                    RAISE EXCEPTION 'supplier advance bank account must be active and use the same currency';
                END IF;
                SELECT account_type,is_active INTO v_advance_type,v_advance_active
                  FROM public.accounts
                 WHERE tenant_id=NEW.tenant_id AND id=NEW.advance_account_id;
                IF NOT FOUND OR v_advance_type <> 'ASSET' OR NOT v_advance_active THEN
                    RAISE EXCEPTION 'supplier advance account must be an active asset account';
                END IF;
                SELECT status,currency INTO v_journal_status,v_journal_currency
                  FROM public.journal_entries
                 WHERE tenant_id=NEW.tenant_id AND id=NEW.posted_journal_id;
                IF NOT FOUND OR v_journal_status <> 'POSTED' OR v_journal_currency <> NEW.currency THEN
                    RAISE EXCEPTION 'paid supplier advance requires a posted journal in the same currency';
                END IF;
                SELECT count(*) INTO v_line_count
                  FROM public.journal_lines
                 WHERE tenant_id=NEW.tenant_id AND journal_id=NEW.posted_journal_id;
                IF v_line_count <> 2
                   OR NOT EXISTS (
                       SELECT 1 FROM public.journal_lines
                        WHERE tenant_id=NEW.tenant_id AND journal_id=NEW.posted_journal_id
                          AND account_id=NEW.advance_account_id AND debit=NEW.amount AND credit=0
                   )
                   OR NOT EXISTS (
                       SELECT 1 FROM public.journal_lines
                        WHERE tenant_id=NEW.tenant_id AND journal_id=NEW.posted_journal_id
                          AND account_id=v_bank_ledger AND credit=NEW.amount AND debit=0
                   ) THEN
                    RAISE EXCEPTION 'advance payment journal must debit the advance asset and credit its bank account';
                END IF;
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_supplier_advance_guard
        BEFORE INSERT OR UPDATE OR DELETE ON supplier_advances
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
        AS $supplier_advance_allocation$
        DECLARE
            v_advance_supplier uuid;
            v_advance_currency text;
            v_advance_amount numeric;
            v_advance_status text;
            v_advance_account uuid;
            v_invoice_supplier uuid;
            v_invoice_currency text;
            v_invoice_total numeric;
            v_invoice_status text;
            v_invoice_journal uuid;
            v_application_currency text;
            v_application_status text;
            v_advance_used numeric;
            v_invoice_advance_used numeric;
            v_invoice_paid numeric;
            v_ap_account uuid;
            v_ap_count integer;
            v_application_line_count integer;
        BEGIN
            IF TG_OP <> 'INSERT' THEN
                RAISE EXCEPTION 'supplier advance allocations are immutable';
            END IF;

            SELECT supplier_id,currency,amount,status,advance_account_id
              INTO v_advance_supplier,v_advance_currency,v_advance_amount,v_advance_status,v_advance_account
              FROM public.supplier_advances
             WHERE tenant_id=NEW.tenant_id AND id=NEW.advance_id
             FOR UPDATE;
            IF NOT FOUND OR v_advance_status NOT IN ('PAID','PARTIALLY_APPLIED') THEN
                RAISE EXCEPTION 'only paid advances with remaining balance can be applied';
            END IF;

            SELECT supplier_id,currency,total_amount,status,posted_journal_id
              INTO v_invoice_supplier,v_invoice_currency,v_invoice_total,v_invoice_status,v_invoice_journal
              FROM public.supplier_invoices
             WHERE tenant_id=NEW.tenant_id AND id=NEW.invoice_id
             FOR UPDATE;
            IF NOT FOUND OR v_invoice_status <> 'POSTED'
               OR v_invoice_supplier <> v_advance_supplier
               OR v_invoice_currency <> v_advance_currency THEN
                RAISE EXCEPTION 'advance and posted supplier invoice must match supplier and currency';
            END IF;

            SELECT currency,status INTO v_application_currency,v_application_status
              FROM public.journal_entries
             WHERE tenant_id=NEW.tenant_id AND id=NEW.journal_id;
            IF NOT FOUND OR v_application_status <> 'POSTED' OR v_application_currency <> v_advance_currency THEN
                RAISE EXCEPTION 'advance application requires a posted journal in the same currency';
            END IF;

            SELECT count(*)
              INTO v_ap_count
              FROM public.journal_lines l
              JOIN public.accounts a ON a.tenant_id=l.tenant_id AND a.id=l.account_id
             WHERE l.tenant_id=NEW.tenant_id AND l.journal_id=v_invoice_journal
               AND l.credit>0 AND l.debit=0 AND a.account_type='LIABILITY' AND a.is_active=true;
            IF v_ap_count <> 1 THEN
                RAISE EXCEPTION 'supplier invoice must have exactly one AP liability credit account';
            END IF;
            SELECT l.account_id
              INTO v_ap_account
              FROM public.journal_lines l
              JOIN public.accounts a ON a.tenant_id=l.tenant_id AND a.id=l.account_id
             WHERE l.tenant_id=NEW.tenant_id AND l.journal_id=v_invoice_journal
               AND l.credit>0 AND l.debit=0 AND a.account_type='LIABILITY' AND a.is_active=true
             LIMIT 1;

            SELECT count(*) INTO v_application_line_count
              FROM public.journal_lines
             WHERE tenant_id=NEW.tenant_id AND journal_id=NEW.journal_id;
            IF v_application_line_count <> 2 OR NOT EXISTS (
                SELECT 1 FROM public.journal_lines l
                 WHERE l.tenant_id=NEW.tenant_id AND l.journal_id=NEW.journal_id
                   AND l.account_id=v_ap_account AND l.debit=NEW.amount AND l.credit=0
            ) OR NOT EXISTS (
                SELECT 1 FROM public.journal_lines l
                 WHERE l.tenant_id=NEW.tenant_id AND l.journal_id=NEW.journal_id
                   AND l.account_id=v_advance_account AND l.credit=NEW.amount AND l.debit=0
            ) THEN
                RAISE EXCEPTION 'application journal must debit the invoice AP account and credit the advance asset account';
            END IF;

            SELECT COALESCE(sum(amount),0) INTO v_advance_used
              FROM public.supplier_advance_allocations
             WHERE tenant_id=NEW.tenant_id AND advance_id=NEW.advance_id;
            IF NEW.amount <= 0 OR NEW.amount > v_advance_amount-v_advance_used THEN
                RAISE EXCEPTION 'advance application exceeds remaining advance';
            END IF;

            SELECT COALESCE(sum(a.amount),0) INTO v_invoice_paid
              FROM public.supplier_payment_allocations a
              JOIN public.supplier_payments p ON p.tenant_id=a.tenant_id AND p.id=a.payment_id
             WHERE a.tenant_id=NEW.tenant_id AND a.invoice_id=NEW.invoice_id AND p.status='POSTED';
            SELECT COALESCE(sum(amount),0) INTO v_invoice_advance_used
              FROM public.supplier_advance_allocations
             WHERE tenant_id=NEW.tenant_id AND invoice_id=NEW.invoice_id;
            IF NEW.amount > v_invoice_total-v_invoice_paid-v_invoice_advance_used THEN
                RAISE EXCEPTION 'advance application exceeds remaining invoice payable';
            END IF;

            RETURN NEW;
        END;
        $supplier_advance_allocation$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_supplier_advance_allocation_immutable
        BEFORE INSERT OR UPDATE OR DELETE ON supplier_advance_allocations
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
    op.drop_index("ix_supplier_payment_allocations_tenant_invoice", table_name="supplier_payment_allocations")
    op.execute("DROP TRIGGER IF EXISTS trg_supplier_advance_allocation_immutable ON supplier_advance_allocations")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_supplier_advance_allocation()")
    op.execute("DROP TRIGGER IF EXISTS trg_supplier_advance_guard ON supplier_advances")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_supplier_advance()")
    for table in ("supplier_advance_allocations", "supplier_advances"):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
    op.drop_index("ix_supplier_advance_allocations_tenant_created_by", table_name="supplier_advance_allocations")
    op.drop_index("ix_supplier_advance_allocations_tenant_journal", table_name="supplier_advance_allocations")
    op.drop_index("ix_supplier_advance_allocations_tenant_invoice", table_name="supplier_advance_allocations")
    op.drop_index("ix_supplier_advance_allocations_tenant_advance", table_name="supplier_advance_allocations")
    op.drop_table("supplier_advance_allocations")
    op.drop_index("ix_supplier_advances_tenant_journal", table_name="supplier_advances")
    op.drop_index("ix_supplier_advances_tenant_advance_account", table_name="supplier_advances")
    op.drop_index("ix_supplier_advances_tenant_bank_account", table_name="supplier_advances")
    op.drop_index("ix_supplier_advances_tenant_approved_by", table_name="supplier_advances")
    op.drop_index("ix_supplier_advances_tenant_requested_by", table_name="supplier_advances")
    op.drop_index("ix_supplier_advances_tenant_supplier_status", table_name="supplier_advances")
    op.drop_table("supplier_advances")

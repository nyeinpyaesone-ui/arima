"""Add AR collections dunning levels, actions and promise-to-pay records.

Revision ID: 0031_ar_collections
Revises: 0030_audit_chain
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0031_ar_collections"
down_revision = "0030_audit_chain"
branch_labels = None
depends_on = None

TABLES = ("dunning_levels", "dunning_actions", "customer_promises")


def upgrade():
    op.create_table(
        "dunning_levels",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("level_number", sa.Integer(), nullable=False),
        sa.Column("name", sa.String(80), nullable=False),
        sa.Column("days_overdue_min", sa.Integer(), nullable=False),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_dunning_levels_tenant_id"),
        sa.UniqueConstraint("tenant_id", "level_number", name="uq_dunning_levels_tenant_number"),
        sa.CheckConstraint("level_number BETWEEN 1 AND 10", name="ck_dunning_levels_number"),
        sa.CheckConstraint("char_length(btrim(name)) BETWEEN 1 AND 80", name="ck_dunning_levels_name"),
        sa.CheckConstraint("days_overdue_min BETWEEN 0 AND 3650", name="ck_dunning_levels_days"),
    )
    op.create_index(
        "ix_dunning_levels_tenant_active",
        "dunning_levels",
        ["tenant_id", "is_active", "days_overdue_min"],
    )

    op.create_table(
        "dunning_actions",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("level_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("action_type", sa.String(16), nullable=False),
        sa.Column("occurred_on", sa.Date(), nullable=False),
        sa.Column("note", sa.String(1000), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "invoice_id"],
            ["sales_invoices.tenant_id", "sales_invoices.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "level_id"],
            ["dunning_levels.tenant_id", "dunning_levels.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_dunning_actions_tenant_id"),
        sa.CheckConstraint(
            "action_type IN ('REMINDER','CALL','EMAIL','LETTER','OTHER')",
            name="ck_dunning_actions_type",
        ),
    )
    op.create_index(
        "ix_dunning_actions_tenant_invoice_occurred",
        "dunning_actions",
        ["tenant_id", "invoice_id", "occurred_on", "created_at"],
    )
    op.create_index("ix_dunning_actions_tenant_level", "dunning_actions", ["tenant_id", "level_id"])

    op.create_table(
        "customer_promises",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("promised_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("promised_on", sa.Date(), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="OPEN"),
        sa.Column("note", sa.String(1000), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("resolved_by", postgresql.UUID(as_uuid=True)),
        sa.Column("resolved_at", sa.DateTime(timezone=True)),
        sa.Column("resolution_note", sa.String(1000), nullable=False, server_default=""),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "invoice_id"],
            ["sales_invoices.tenant_id", "sales_invoices.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "resolved_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_customer_promises_tenant_id"),
        sa.CheckConstraint("promised_amount > 0", name="ck_customer_promises_amount"),
        sa.CheckConstraint(
            "status IN ('OPEN','KEPT','BROKEN','CANCELLED')",
            name="ck_customer_promises_status",
        ),
        sa.CheckConstraint(
            "(status = 'OPEN' AND resolved_by IS NULL AND resolved_at IS NULL AND resolution_note = '') OR "
            "(status <> 'OPEN' AND resolved_by IS NOT NULL AND resolved_at IS NOT NULL)",
            name="ck_customer_promises_resolution",
        ),
    )
    op.create_index(
        "ix_customer_promises_tenant_invoice_due",
        "customer_promises",
        ["tenant_id", "invoice_id", "promised_on"],
    )
    op.create_index(
        "ix_customer_promises_tenant_status_due",
        "customer_promises",
        ["tenant_id", "status", "promised_on"],
    )
    op.create_index(
        "uq_customer_promises_open_invoice",
        "customer_promises",
        ["tenant_id", "invoice_id"],
        unique=True,
        postgresql_where=sa.text("status = 'OPEN'"),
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
        CREATE OR REPLACE FUNCTION public.arima_guard_dunning_level()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'dunning levels cannot be deleted';
            END IF;
            IF TG_OP = 'INSERT' THEN
                IF NEW.is_active IS DISTINCT FROM true THEN
                    RAISE EXCEPTION 'dunning levels must be created active';
                END IF;
                RETURN NEW;
            END IF;
            IF NOT OLD.is_active OR NEW.is_active THEN
                RAISE EXCEPTION 'dunning levels can only transition from active to inactive';
            END IF;
            IF ROW(NEW.id, NEW.tenant_id, NEW.level_number, NEW.name,
                   NEW.days_overdue_min, NEW.created_by, NEW.created_at)
               IS DISTINCT FROM
               ROW(OLD.id, OLD.tenant_id, OLD.level_number, OLD.name,
                   OLD.days_overdue_min, OLD.created_by, OLD.created_at) THEN
                RAISE EXCEPTION 'dunning level definition is immutable after creation';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_dunning_level_guard
        BEFORE INSERT OR UPDATE OR DELETE ON public.dunning_levels
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_dunning_level()
        """
    )

    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_dunning_action()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        DECLARE
            v_invoice_status text;
            v_invoice_created date;
            v_days_overdue integer;
            v_outstanding numeric;
            v_level_active boolean;
            v_level_days integer;
        BEGIN
            IF TG_OP <> 'INSERT' THEN
                RAISE EXCEPTION 'dunning actions are append-only';
            END IF;

            SELECT i.status, i.created_at::date,
                   GREATEST(NEW.occurred_on - COALESCE(i.due_date, NEW.occurred_on), 0),
                   (i.total_amount - COALESCE((
                       SELECT SUM(a.amount)
                         FROM public.customer_receipt_allocations a
                         JOIN public.customer_receipts r
                           ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                        WHERE a.tenant_id = i.tenant_id
                          AND a.invoice_id = i.id
                          AND r.status = 'POSTED'
                          AND r.received_on <= NEW.occurred_on
                   ), 0))
              INTO v_invoice_status, v_invoice_created, v_days_overdue, v_outstanding
              FROM public.sales_invoices i
             WHERE i.tenant_id = NEW.tenant_id AND i.id = NEW.invoice_id;
            IF NOT FOUND OR v_invoice_status <> 'POSTED' THEN
                RAISE EXCEPTION 'dunning action requires a posted sales invoice';
            END IF;
            IF NEW.occurred_on < v_invoice_created THEN
                RAISE EXCEPTION 'dunning action cannot predate the invoice';
            END IF;
            IF v_outstanding <= 0 THEN
                RAISE EXCEPTION 'dunning action requires an outstanding invoice balance';
            END IF;

            SELECT l.is_active, l.days_overdue_min
              INTO v_level_active, v_level_days
              FROM public.dunning_levels l
             WHERE l.tenant_id = NEW.tenant_id AND l.id = NEW.level_id;
            IF NOT FOUND OR NOT v_level_active THEN
                RAISE EXCEPTION 'dunning action requires an active dunning level';
            END IF;
            IF v_days_overdue < v_level_days THEN
                RAISE EXCEPTION 'dunning level days-overdue threshold is not met';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_dunning_action_guard
        BEFORE INSERT OR UPDATE OR DELETE ON public.dunning_actions
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_dunning_action()
        """
    )

    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_customer_promise()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        DECLARE
            v_invoice_status text;
            v_outstanding numeric;
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'customer promises cannot be deleted';
            END IF;
            IF TG_OP = 'INSERT' THEN
                IF NEW.status <> 'OPEN'
                   OR NEW.resolved_by IS NOT NULL
                   OR NEW.resolved_at IS NOT NULL
                   OR NEW.resolution_note <> '' THEN
                    RAISE EXCEPTION 'customer promises must be created OPEN';
                END IF;
                IF NEW.promised_on < CURRENT_DATE THEN
                    RAISE EXCEPTION 'promise date cannot be in the past';
                END IF;

                SELECT i.status,
                       (i.total_amount - COALESCE((
                           SELECT SUM(a.amount)
                             FROM public.customer_receipt_allocations a
                             JOIN public.customer_receipts r
                               ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                            WHERE a.tenant_id = i.tenant_id
                              AND a.invoice_id = i.id
                              AND r.status = 'POSTED'
                              AND r.received_on <= CURRENT_DATE
                       ), 0))
                  INTO v_invoice_status, v_outstanding
                  FROM public.sales_invoices i
                 WHERE i.tenant_id = NEW.tenant_id AND i.id = NEW.invoice_id;
                IF NOT FOUND OR v_invoice_status <> 'POSTED' THEN
                    RAISE EXCEPTION 'promise requires a posted sales invoice';
                END IF;
                IF v_outstanding <= 0 OR NEW.promised_amount > v_outstanding THEN
                    RAISE EXCEPTION 'promise amount exceeds invoice outstanding balance';
                END IF;
                RETURN NEW;
            END IF;

            IF OLD.status <> 'OPEN' THEN
                RAISE EXCEPTION 'resolved customer promises are final';
            END IF;
            IF NEW.status NOT IN ('KEPT','BROKEN','CANCELLED') THEN
                RAISE EXCEPTION 'invalid customer promise resolution status';
            END IF;
            IF NEW.resolved_by IS NULL OR NEW.resolved_at IS NULL THEN
                RAISE EXCEPTION 'promise resolution requires resolver and timestamp';
            END IF;
            IF ROW(NEW.id, NEW.tenant_id, NEW.invoice_id, NEW.promised_amount,
                   NEW.promised_on, NEW.note, NEW.created_by, NEW.created_at)
               IS DISTINCT FROM
               ROW(OLD.id, OLD.tenant_id, OLD.invoice_id, OLD.promised_amount,
                   OLD.promised_on, OLD.note, OLD.created_by, OLD.created_at) THEN
                RAISE EXCEPTION 'customer promise binding fields are immutable';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER trg_customer_promise_guard
        BEFORE INSERT OR UPDATE OR DELETE ON public.customer_promises
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_customer_promise()
        """
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
          ('95000000-0000-4000-8000-000000000001',
           'finance.collections.read',
           'Read AR collections worklist, dunning levels/actions and promises'),
          ('95000000-0000-4000-8000-000000000002',
           'finance.collections.configure',
           'Configure and deactivate AR dunning levels'),
          ('95000000-0000-4000-8000-000000000003',
           'finance.collections.record',
           'Record AR collection dunning actions'),
          ('95000000-0000-4000-8000-000000000004',
           'finance.collections.promises.create',
           'Create customer promise-to-pay records'),
          ('95000000-0000-4000-8000-000000000005',
           'finance.collections.promises.resolve',
           'Resolve customer promise-to-pay records')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code LIKE 'finance.collections.%')"
    )
    op.execute("DELETE FROM permissions WHERE code LIKE 'finance.collections.%'")

    op.execute("DROP TRIGGER IF EXISTS trg_customer_promise_guard ON public.customer_promises")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_customer_promise()")
    op.execute("DROP TRIGGER IF EXISTS trg_dunning_action_guard ON public.dunning_actions")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_dunning_action()")
    op.execute("DROP TRIGGER IF EXISTS trg_dunning_level_guard ON public.dunning_levels")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_dunning_level()")

    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON public.{table}")

    op.drop_index("uq_customer_promises_open_invoice", table_name="customer_promises")
    op.drop_index("ix_customer_promises_tenant_status_due", table_name="customer_promises")
    op.drop_index("ix_customer_promises_tenant_invoice_due", table_name="customer_promises")
    op.drop_table("customer_promises")

    op.drop_index("ix_dunning_actions_tenant_level", table_name="dunning_actions")
    op.drop_index("ix_dunning_actions_tenant_invoice_occurred", table_name="dunning_actions")
    op.drop_table("dunning_actions")

    op.drop_index("ix_dunning_levels_tenant_active", table_name="dunning_levels")
    op.drop_table("dunning_levels")

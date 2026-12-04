"""Add tenant-scoped double-entry accounting foundations."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0004_finance_core"
down_revision = "0003_oidc_identities"
branch_labels = None
depends_on = None


FINANCE_TABLES = ("accounts", "accounting_periods", "journal_entries", "journal_lines")


def upgrade():
    op.create_table(
        "accounts",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(160), nullable=False),
        sa.Column("account_type", sa.String(20), nullable=False),
        sa.Column("normal_balance", sa.String(6), nullable=False),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_accounts_tenant_id"),
        sa.UniqueConstraint("tenant_id", "code", name="uq_accounts_tenant_code"),
        sa.CheckConstraint(
            "account_type IN ('ASSET', 'LIABILITY', 'EQUITY', 'REVENUE', 'EXPENSE')",
            name="ck_accounts_type",
        ),
        sa.CheckConstraint(
            "normal_balance IN ('DEBIT', 'CREDIT')",
            name="ck_accounts_normal_balance",
        ),
    )
    op.create_index("ix_accounts_tenant_active", "accounts", ["tenant_id", "is_active"])

    op.create_table(
        "accounting_periods",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("name", sa.String(80), nullable=False),
        sa.Column("starts_on", sa.Date(), nullable=False),
        sa.Column("ends_on", sa.Date(), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="OPEN"),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_accounting_periods_tenant_id"),
        sa.UniqueConstraint("tenant_id", "name", name="uq_accounting_periods_tenant_name"),
        sa.CheckConstraint("starts_on <= ends_on", name="ck_accounting_period_dates"),
        sa.CheckConstraint("status IN ('OPEN', 'CLOSED')", name="ck_accounting_period_status"),
    )

    op.create_table(
        "journal_entries",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("period_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("journal_number", sa.String(40), nullable=False),
        sa.Column("effective_date", sa.Date(), nullable=False),
        sa.Column("description", sa.String(255), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("posted_at", sa.DateTime(timezone=True), nullable=True),
        sa.ForeignKeyConstraint(
            ["tenant_id", "period_id"],
            ["accounting_periods.tenant_id", "accounting_periods.id"],
            ondelete="RESTRICT",
            name="fk_journal_entries_tenant_period",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "created_by"],
            ["users.tenant_id", "users.id"],
            ondelete="RESTRICT",
            name="fk_journal_entries_tenant_creator",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_journal_entries_tenant_id"),
        sa.UniqueConstraint("tenant_id", "journal_number", name="uq_journal_entries_tenant_number"),
        sa.CheckConstraint("status IN ('DRAFT', 'POSTED')", name="ck_journal_entries_status"),
        sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_journal_entries_currency"),
        sa.CheckConstraint(
            "(status = 'DRAFT' AND posted_at IS NULL) OR "
            "(status = 'POSTED' AND posted_at IS NOT NULL)",
            name="ck_journal_entries_posted_at",
        ),
    )
    op.create_index(
        "ix_journal_entries_tenant_date", "journal_entries", ["tenant_id", "effective_date"]
    )

    op.create_table(
        "journal_lines",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("journal_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("account_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("debit", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("credit", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "journal_id"],
            ["journal_entries.tenant_id", "journal_entries.id"],
            ondelete="RESTRICT",
            name="fk_journal_lines_tenant_journal",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "account_id"],
            ["accounts.tenant_id", "accounts.id"],
            ondelete="RESTRICT",
            name="fk_journal_lines_tenant_account",
        ),
        sa.UniqueConstraint(
            "tenant_id", "journal_id", "line_number", name="uq_journal_lines_number"
        ),
        sa.CheckConstraint("line_number > 0", name="ck_journal_lines_number"),
        sa.CheckConstraint(
            "debit >= 0 AND credit >= 0 AND "
            "((debit > 0 AND credit = 0) OR (credit > 0 AND debit = 0))",
            name="ck_journal_lines_one_sided_amount",
        ),
    )
    op.create_index(
        "ix_journal_lines_tenant_account", "journal_lines", ["tenant_id", "account_id"]
    )

    for table in FINANCE_TABLES:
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
        CREATE FUNCTION arima_validate_posted_journal(
            p_tenant_id uuid,
            p_journal_id uuid
        )
        RETURNS void AS $$
        DECLARE
            v_status text;
            v_period_id uuid;
            v_effective_date date;
            v_period_status text;
            v_period_start date;
            v_period_end date;
            v_line_count bigint;
            v_debit numeric;
            v_credit numeric;
        BEGIN
            SELECT status, period_id, effective_date
            INTO v_status, v_period_id, v_effective_date
            FROM journal_entries
            WHERE tenant_id = p_tenant_id AND id = p_journal_id;

            IF NOT FOUND OR v_status <> 'POSTED' THEN
                RETURN;
            END IF;

            SELECT status, starts_on, ends_on
            INTO v_period_status, v_period_start, v_period_end
            FROM accounting_periods
            WHERE tenant_id = p_tenant_id AND id = v_period_id
            FOR UPDATE;

            IF NOT FOUND OR v_period_status <> 'OPEN'
               OR v_effective_date < v_period_start
               OR v_effective_date > v_period_end THEN
                RAISE EXCEPTION 'journal accounting period is closed or date is outside period';
            END IF;

            SELECT COUNT(*), COALESCE(SUM(debit), 0), COALESCE(SUM(credit), 0)
            INTO v_line_count, v_debit, v_credit
            FROM journal_lines
            WHERE tenant_id = p_tenant_id AND journal_id = p_journal_id;

            IF v_line_count < 2 OR v_debit <= 0 OR v_credit <= 0 OR v_debit <> v_credit THEN
                RAISE EXCEPTION 'posted journal must contain at least two balanced lines';
            END IF;

            IF EXISTS (
                SELECT 1
                FROM journal_lines AS lines
                JOIN accounts
                  ON accounts.tenant_id = lines.tenant_id
                 AND accounts.id = lines.account_id
                WHERE lines.tenant_id = p_tenant_id
                  AND lines.journal_id = p_journal_id
                  AND accounts.is_active = false
            ) THEN
                RAISE EXCEPTION 'posted journal cannot use an inactive account';
            END IF;
        END;
        $$ LANGUAGE plpgsql
        """
    )

    op.execute(
        """
        CREATE FUNCTION arima_validate_posted_journal_trigger()
        RETURNS trigger AS $$
        DECLARE
            v_tenant_id uuid;
            v_journal_id uuid;
        BEGIN
            IF TG_TABLE_NAME = 'journal_entries' THEN
                IF TG_OP = 'DELETE' THEN
                    v_tenant_id := OLD.tenant_id;
                    v_journal_id := OLD.id;
                ELSE
                    v_tenant_id := NEW.tenant_id;
                    v_journal_id := NEW.id;
                END IF;
            ELSE
                IF TG_OP = 'DELETE' THEN
                    v_tenant_id := OLD.tenant_id;
                    v_journal_id := OLD.journal_id;
                ELSE
                    v_tenant_id := NEW.tenant_id;
                    v_journal_id := NEW.journal_id;
                END IF;
            END IF;

            PERFORM arima_validate_posted_journal(v_tenant_id, v_journal_id);
            RETURN NULL;
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE CONSTRAINT TRIGGER journal_entries_balance_check
        AFTER INSERT OR UPDATE ON journal_entries
        DEFERRABLE INITIALLY DEFERRED
        FOR EACH ROW
        EXECUTE FUNCTION arima_validate_posted_journal_trigger()
        """
    )
    op.execute(
        """
        CREATE CONSTRAINT TRIGGER journal_lines_balance_check
        AFTER INSERT OR UPDATE OR DELETE ON journal_lines
        DEFERRABLE INITIALLY DEFERRED
        FOR EACH ROW
        EXECUTE FUNCTION arima_validate_posted_journal_trigger()
        """
    )

    op.execute(
        """
        CREATE FUNCTION arima_prevent_posted_journal_mutation()
        RETURNS trigger AS $$
        DECLARE
            v_status text;
            v_tenant_id uuid;
            v_journal_id uuid;
        BEGIN
            IF TG_TABLE_NAME = 'journal_entries' THEN
                IF OLD.status = 'POSTED' THEN
                    RAISE EXCEPTION 'posted journal entries are immutable';
                END IF;
                IF TG_OP = 'DELETE' THEN
                    RETURN OLD;
                END IF;
                RETURN NEW;
            END IF;

            IF TG_OP = 'DELETE' THEN
                v_tenant_id := OLD.tenant_id;
                v_journal_id := OLD.journal_id;
            ELSIF TG_OP = 'INSERT' THEN
                v_tenant_id := NEW.tenant_id;
                v_journal_id := NEW.journal_id;
            ELSE
                v_tenant_id := OLD.tenant_id;
                v_journal_id := OLD.journal_id;
                IF NEW.tenant_id <> OLD.tenant_id OR NEW.journal_id <> OLD.journal_id THEN
                    RAISE EXCEPTION 'journal lines cannot be moved between journals or tenants';
                END IF;
            END IF;

            SELECT status INTO v_status
            FROM journal_entries
            WHERE tenant_id = v_tenant_id AND id = v_journal_id
            FOR UPDATE;

            IF v_status = 'POSTED' THEN
                RAISE EXCEPTION 'posted journal lines are immutable';
            END IF;

            IF TG_OP = 'DELETE' THEN
                RETURN OLD;
            END IF;
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE TRIGGER journal_entries_immutable
        BEFORE UPDATE OR DELETE ON journal_entries
        FOR EACH ROW
        EXECUTE FUNCTION arima_prevent_posted_journal_mutation()
        """
    )
    op.execute(
        """
        CREATE TRIGGER journal_lines_immutable
        BEFORE INSERT OR UPDATE OR DELETE ON journal_lines
        FOR EACH ROW
        EXECUTE FUNCTION arima_prevent_posted_journal_mutation()
        """
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('50000000-0000-4000-8000-000000000001', 'accounting.accounts.read', 'Read chart of accounts'),
        ('50000000-0000-4000-8000-000000000002', 'accounting.accounts.create', 'Create chart of accounts'),
        ('50000000-0000-4000-8000-000000000003', 'accounting.periods.read', 'Read accounting periods'),
        ('50000000-0000-4000-8000-000000000004', 'accounting.periods.create', 'Create accounting periods'),
        ('50000000-0000-4000-8000-000000000005', 'accounting.periods.close', 'Close accounting periods'),
        ('50000000-0000-4000-8000-000000000006', 'accounting.journals.read', 'Read journal entries'),
        ('50000000-0000-4000-8000-000000000007', 'accounting.journals.create', 'Create draft journal entries'),
        ('50000000-0000-4000-8000-000000000008', 'accounting.journals.post', 'Post balanced journal entries')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        """
        DELETE FROM permissions
        WHERE code IN (
            'accounting.accounts.read',
            'accounting.accounts.create',
            'accounting.periods.read',
            'accounting.periods.create',
            'accounting.periods.close',
            'accounting.journals.read',
            'accounting.journals.create',
            'accounting.journals.post'
        )
        """
    )

    op.execute("DROP TRIGGER IF EXISTS journal_lines_immutable ON journal_lines")
    op.execute("DROP TRIGGER IF EXISTS journal_entries_immutable ON journal_entries")
    op.execute("DROP FUNCTION IF EXISTS arima_prevent_posted_journal_mutation()")
    op.execute("DROP TRIGGER IF EXISTS journal_lines_balance_check ON journal_lines")
    op.execute("DROP TRIGGER IF EXISTS journal_entries_balance_check ON journal_entries")
    op.execute("DROP FUNCTION IF EXISTS arima_validate_posted_journal_trigger()")
    op.execute("DROP FUNCTION IF EXISTS arima_validate_posted_journal(uuid, uuid)")

    for table in FINANCE_TABLES:
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")

    op.drop_index("ix_journal_lines_tenant_account", table_name="journal_lines")
    op.drop_table("journal_lines")
    op.drop_index("ix_journal_entries_tenant_date", table_name="journal_entries")
    op.drop_table("journal_entries")
    op.drop_table("accounting_periods")
    op.drop_index("ix_accounts_tenant_active", table_name="accounts")
    op.drop_table("accounts")

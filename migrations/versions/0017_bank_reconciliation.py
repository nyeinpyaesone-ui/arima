"""Link bank statement matches to immutable posted ledger lines."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0017_bank_reconciliation"
down_revision = "0016_people_manufacturing_outbox"
branch_labels = None
depends_on = None


def upgrade():
    # Composite tenant foreign keys require an explicit unique key on this pair.
    op.create_unique_constraint(
        "uq_journal_lines_tenant_id", "journal_lines", ["tenant_id", "id"]
    )
    op.add_column(
        "bank_reconciliation_lines",
        sa.Column("journal_line_id", postgresql.UUID(as_uuid=True), nullable=True),
    )
    op.create_foreign_key(
        "fk_bank_reconciliation_lines_journal_tenant",
        "bank_reconciliation_lines",
        "journal_lines",
        ["tenant_id", "journal_line_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_unique_constraint(
        "uq_bank_reconciliation_journal_line",
        "bank_reconciliation_lines",
        ["tenant_id", "journal_line_id"],
    )
    op.create_index(
        "ix_bank_reconciliation_lines_journal",
        "bank_reconciliation_lines",
        ["tenant_id", "journal_line_id"],
    )
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('17000000-0000-4000-8000-000000000001',
         'treasury.bank_reconciliations.create',
         'Reconcile bank statement lines against posted ledger entries')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM permissions WHERE code = 'treasury.bank_reconciliations.create'"
    )
    op.drop_index(
        "ix_bank_reconciliation_lines_journal",
        table_name="bank_reconciliation_lines",
    )
    op.drop_constraint(
        "uq_bank_reconciliation_journal_line",
        "bank_reconciliation_lines",
        type_="unique",
    )
    op.drop_constraint(
        "fk_bank_reconciliation_lines_journal_tenant",
        "bank_reconciliation_lines",
        type_="foreignkey",
    )
    op.drop_column("bank_reconciliation_lines", "journal_line_id")
    op.drop_constraint(
        "uq_journal_lines_tenant_id", "journal_lines", type_="unique"
    )

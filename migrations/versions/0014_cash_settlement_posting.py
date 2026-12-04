"""Add ledger-linked cash settlements for customer receipts and supplier payments."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0014_cash_settlement_posting"
down_revision = "0013_invoice_ledger_posting"
branch_labels = None
depends_on = None


def upgrade():
    for table in ("customer_receipts", "supplier_payments"):
        op.add_column(table, sa.Column("bank_account_id", postgresql.UUID(as_uuid=True)))
        op.add_column(table, sa.Column("posted_journal_id", postgresql.UUID(as_uuid=True)))
        op.create_foreign_key(
            f"fk_{table}_bank_account_tenant",
            table,
            "bank_accounts",
            ["tenant_id", "bank_account_id"],
            ["tenant_id", "id"],
            ondelete="RESTRICT",
        )
        op.create_foreign_key(
            f"fk_{table}_posted_journal_tenant",
            table,
            "journal_entries",
            ["tenant_id", "posted_journal_id"],
            ["tenant_id", "id"],
            ondelete="RESTRICT",
        )
        op.create_unique_constraint(
            f"uq_{table}_posted_journal_tenant",
            table,
            ["tenant_id", "posted_journal_id"],
        )
    op.add_column("bank_accounts", sa.Column("ledger_account_id", postgresql.UUID(as_uuid=True)))
    op.create_foreign_key(
        "fk_bank_accounts_ledger_account_tenant",
        "bank_accounts",
        "accounts",
        ["tenant_id", "ledger_account_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_unique_constraint(
        "uq_bank_accounts_ledger_account_tenant",
        "bank_accounts",
        ["tenant_id", "ledger_account_id"],
    )
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('94000000-0000-4000-8000-000000000001', 'finance.customer_receipts.post', 'Post allocated customer receipts to the ledger'),
        ('94000000-0000-4000-8000-000000000002', 'finance.supplier_payments.post', 'Post allocated supplier payments to the ledger'),
        ('94000000-0000-4000-8000-000000000003', 'treasury.bank_accounts.map_ledger', 'Map bank accounts to general ledger accounts')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM permissions WHERE code IN ('finance.customer_receipts.post', 'finance.supplier_payments.post', 'treasury.bank_accounts.map_ledger')"
    )
    op.drop_constraint("uq_bank_accounts_ledger_account_tenant", "bank_accounts", type_="unique")
    op.drop_constraint("fk_bank_accounts_ledger_account_tenant", "bank_accounts", type_="foreignkey")
    op.drop_column("bank_accounts", "ledger_account_id")
    for table in ("supplier_payments", "customer_receipts"):
        op.drop_constraint(f"uq_{table}_posted_journal_tenant", table, type_="unique")
        op.drop_constraint(f"fk_{table}_posted_journal_tenant", table, type_="foreignkey")
        op.drop_constraint(f"fk_{table}_bank_account_tenant", table, type_="foreignkey")
        op.drop_column(table, "posted_journal_id")
        op.drop_column(table, "bank_account_id")

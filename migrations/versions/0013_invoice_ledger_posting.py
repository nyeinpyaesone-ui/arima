"""Add auditable ledger posting links for sales and supplier invoices."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0013_invoice_ledger_posting"
down_revision = "0012_pos_session_close"
branch_labels = None
depends_on = None


def upgrade():
    for table in ("sales_invoices", "supplier_invoices"):
        op.add_column(table, sa.Column("posted_journal_id", postgresql.UUID(as_uuid=True)))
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
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('93000000-0000-4000-8000-000000000001', 'sales.invoices.post', 'Post sales invoices to the general ledger'),
        ('93000000-0000-4000-8000-000000000002', 'finance.supplier_invoices.post', 'Post supplier invoices to the general ledger')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM permissions WHERE code IN ('sales.invoices.post', 'finance.supplier_invoices.post')"
    )
    for table in ("supplier_invoices", "sales_invoices"):
        op.drop_constraint(f"uq_{table}_posted_journal_tenant", table, type_="unique")
        op.drop_constraint(f"fk_{table}_posted_journal_tenant", table, type_="foreignkey")
        op.drop_column(table, "posted_journal_id")

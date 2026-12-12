"""Add partial indexes for tenant-scoped AR/AP aging reports."""

import sqlalchemy as sa
from alembic import op

revision = "0027_aging_report_indexes"
down_revision = "0026_supplier_advances_force_rls"
branch_labels = None
depends_on = None


def upgrade():
    # Build outside the migration transaction to avoid blocking invoice and
    # settlement writes while the indexes are populated on existing tenants.
    with op.get_context().autocommit_block():
        op.create_index(
            "ix_sales_invoices_aging_posted_tenant_created",
            "sales_invoices",
            ["tenant_id", "created_at"],
            postgresql_where=sa.text("status = 'POSTED'"),
            postgresql_concurrently=True,
        )
        op.create_index(
            "ix_supplier_invoices_aging_posted_tenant_created",
            "supplier_invoices",
            ["tenant_id", "created_at"],
            postgresql_where=sa.text("status = 'POSTED'"),
            postgresql_concurrently=True,
        )
        op.create_index(
            "ix_customer_receipts_aging_posted_tenant_date",
            "customer_receipts",
            ["tenant_id", "received_on", "id"],
            postgresql_where=sa.text("status = 'POSTED'"),
            postgresql_concurrently=True,
        )
        op.create_index(
            "ix_supplier_payments_aging_posted_tenant_date",
            "supplier_payments",
            ["tenant_id", "paid_on", "id"],
            postgresql_where=sa.text("status = 'POSTED'"),
            postgresql_concurrently=True,
        )
        op.create_index(
            "ix_journal_entries_aging_posted_tenant_date",
            "journal_entries",
            ["tenant_id", "effective_date", "id"],
            postgresql_where=sa.text("status = 'POSTED'"),
            postgresql_concurrently=True,
        )


def downgrade():
    with op.get_context().autocommit_block():
        op.drop_index(
            "ix_journal_entries_aging_posted_tenant_date",
            table_name="journal_entries",
            postgresql_concurrently=True,
        )
        op.drop_index(
            "ix_supplier_payments_aging_posted_tenant_date",
            table_name="supplier_payments",
            postgresql_concurrently=True,
        )
        op.drop_index(
            "ix_customer_receipts_aging_posted_tenant_date",
            table_name="customer_receipts",
            postgresql_concurrently=True,
        )
        op.drop_index(
            "ix_supplier_invoices_aging_posted_tenant_created",
            table_name="supplier_invoices",
            postgresql_concurrently=True,
        )
        op.drop_index(
            "ix_sales_invoices_aging_posted_tenant_created",
            table_name="sales_invoices",
            postgresql_concurrently=True,
        )

"""Prevent duplicate supplier invoice references per supplier and tenant."""

import sqlalchemy as sa
from alembic import op

revision = "0022_supplier_invoice_reference_uniqueness"
down_revision = "0021_supplier_invoice_match_indexes"
branch_labels = None
depends_on = None


def upgrade():
    # Fail closed if historical data already contains normalized duplicates.
    # This prevents a migration from silently choosing or discarding a document.
    op.execute(
        """
        DO $$
        BEGIN
            IF EXISTS (
                SELECT 1
                FROM supplier_invoices
                GROUP BY tenant_id, supplier_id, lower(btrim(invoice_number))
                HAVING count(*) > 1
            ) THEN
                RAISE EXCEPTION
                    'duplicate normalized supplier invoice references exist; reconcile them before migration';
            END IF;
        END;
        $$
        """
    )

    # Replace the tenant-wide constraint with the real-world supplier-scoped
    # identity rule. The expression also treats case and surrounding whitespace
    # consistently, and the unique index remains concurrency-safe.
    op.drop_constraint(
        "uq_supplier_invoices_number",
        "supplier_invoices",
        type_="unique",
    )
    op.create_index(
        "uq_supplier_invoice_supplier_ref_norm",
        "supplier_invoices",
        ["tenant_id", "supplier_id", sa.text("lower(btrim(invoice_number))")],
        unique=True,
    )


def downgrade():
    # The former tenant-wide rule cannot be restored if two suppliers now have
    # the same reference. Refuse downgrade rather than failing halfway through.
    op.execute(
        """
        DO $$
        BEGIN
            IF EXISTS (
                SELECT 1
                FROM supplier_invoices
                GROUP BY tenant_id, invoice_number
                HAVING count(*) > 1
            ) THEN
                RAISE EXCEPTION
                    'cannot restore tenant-wide supplier invoice reference uniqueness while cross-supplier duplicates exist';
            END IF;
        END;
        $$
        """
    )
    op.drop_index(
        "uq_supplier_invoice_supplier_ref_norm",
        table_name="supplier_invoices",
    )
    op.create_unique_constraint(
        "uq_supplier_invoices_number",
        "supplier_invoices",
        ["tenant_id", "invoice_number"],
    )

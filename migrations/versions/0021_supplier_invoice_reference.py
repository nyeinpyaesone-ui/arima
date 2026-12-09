"""Scope supplier invoice reference uniqueness to supplier and normalize references."""

import sqlalchemy as sa
from alembic import op

revision = "0021_supplier_invoice_reference"
down_revision = "0020_outbox_worker"
branch_labels = None
depends_on = None


def upgrade():
    # Fail before changing constraints if existing records collide under the
    # normalized supplier-reference rule. Operators must resolve these records
    # explicitly; a migration must never merge or rewrite financial documents.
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
                    'duplicate supplier invoice references exist after trim/case normalization; resolve them before migration 0021';
            END IF;
        END;
        $$
        """
    )

    # The former tenant-wide constraint incorrectly prevented two different
    # suppliers from using the same invoice reference. The expression index
    # prevents duplicates for the same supplier despite case/outer whitespace.
    op.drop_constraint(
        "uq_supplier_invoices_number",
        "supplier_invoices",
        type_="unique",
    )
    op.create_index(
        "uq_supplier_invoices_supplier_reference",
        "supplier_invoices",
        [
            "tenant_id",
            "supplier_id",
            sa.text("lower(btrim(invoice_number))"),
        ],
        unique=True,
    )


def downgrade():
    # Restore the former tenant-wide uniqueness only when it is valid. If
    # different suppliers now share a reference, fail safely instead of
    # deleting or renumbering accounting evidence.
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
                    'tenant-wide supplier invoice references are not unique; resolve collisions before downgrade';
            END IF;
        END;
        $$
        """
    )
    op.drop_index(
        "uq_supplier_invoices_supplier_reference",
        table_name="supplier_invoices",
    )
    op.create_unique_constraint(
        "uq_supplier_invoices_number",
        "supplier_invoices",
        ["tenant_id", "invoice_number"],
    )

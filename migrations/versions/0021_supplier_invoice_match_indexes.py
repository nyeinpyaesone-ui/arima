"""Index supplier invoice lines for locked three-way match queries."""

import sqlalchemy as sa
from alembic import op

revision = "0021_supplier_invoice_match_indexes"
down_revision = "0020_outbox_worker"
branch_labels = None
depends_on = None


def upgrade():
    # Posting locks each PO line, then sums prior posted invoice consumption.
    # Keep the lookup tenant-scoped and avoid indexing non-PO invoice lines.
    op.create_index(
        "ix_supplier_invoice_lines_po_match",
        "supplier_invoice_lines",
        ["tenant_id", "purchase_order_line_id", "invoice_id"],
        postgresql_where=sa.text("purchase_order_line_id IS NOT NULL"),
    )


def downgrade():
    op.drop_index(
        "ix_supplier_invoice_lines_po_match",
        table_name="supplier_invoice_lines",
    )

"""Merge supplier invoice matching and reference-uniqueness revisions."""

revision = "0022_merge_supplier_invoice_guards"
down_revision = (
    "0021_supplier_invoice_match_indexes",
    "0021_supplier_invoice_reference",
)
branch_labels = None
depends_on = None


def upgrade():
    # Both parent revisions are additive and independently safe to apply.
    pass


def downgrade():
    # A merge revision owns no schema objects; downgrade the parent revisions
    # explicitly through Alembic's normal dependency traversal.
    pass

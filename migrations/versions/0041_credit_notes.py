"""Add sales credit notes and credit note lines.

Revision ID: 0041_credit_notes
Revises: 0040_uom_integration_procurement
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0041_credit_notes"
down_revision = "0040_uom_integration_procurement"
branch_labels = None
depends_on = None


def upgrade():
    op.create_table(
        "credit_notes",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("customer_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("sales_invoice_id", postgresql.UUID(as_uuid=True), nullable=True),
        sa.Column("credit_note_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("subtotal", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("tax_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("total_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("reason", sa.Text(), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("posted_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("posted_journal_id", postgresql.UUID(as_uuid=True), nullable=True),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "customer_id"],
            ["customers.tenant_id", "customers.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "sales_invoice_id"],
            ["sales_invoices.tenant_id", "sales_invoices.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "created_by"],
            ["users.tenant_id", "users.id"],
            ondelete="RESTRICT",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "posted_journal_id"],
            ["journal_entries.tenant_id", "journal_entries.id"],
            ondelete="RESTRICT",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_credit_notes_tenant_id"),
        sa.UniqueConstraint(
            "tenant_id", "credit_note_number", name="uq_credit_notes_tenant_number"
        ),
        sa.CheckConstraint(
            "subtotal >= 0 AND tax_amount >= 0 AND total_amount = subtotal + tax_amount",
            name="ck_credit_notes_total",
        ),
        sa.CheckConstraint(
            "status IN ('DRAFT','POSTED','VOID')", name="ck_credit_notes_status"
        ),
        sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_credit_notes_currency"),
    )
    op.create_index(
        "ix_credit_notes_tenant_customer",
        "credit_notes",
        ["tenant_id", "customer_id"],
    )
    op.create_index(
        "ix_credit_notes_tenant_status",
        "credit_notes",
        ["tenant_id", "status"],
    )

    op.create_table(
        "credit_note_lines",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("credit_note_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=True),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "credit_note_id"],
            ["credit_notes.tenant_id", "credit_notes.id"],
            ondelete="CASCADE",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "item_id"],
            ["inventory_items.tenant_id", "inventory_items.id"],
            ondelete="RESTRICT",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_credit_note_lines_tenant_id"),
        sa.UniqueConstraint(
            "tenant_id", "credit_note_id", "line_number", name="uq_credit_note_lines_number"
        ),
        sa.CheckConstraint("quantity > 0 AND amount >= 0 AND unit_price >= 0", name="ck_credit_note_lines_amounts"),
    )
    op.create_index(
        "ix_credit_note_lines_tenant_note",
        "credit_note_lines",
        ["tenant_id", "credit_note_id"],
    )

    for table in ("credit_notes", "credit_note_lines"):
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
        INSERT INTO permissions (id, code, description) VALUES
          ('75000000-0000-4000-8000-000000000001', 'finance.credit_notes.create', 'Create sales credit notes'),
          ('75000000-0000-4000-8000-000000000002', 'finance.credit_notes.read', 'Read sales credit notes'),
          ('75000000-0000-4000-8000-000000000003', 'finance.credit_notes.post', 'Post sales credit notes')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code IN ('finance.credit_notes.create','finance.credit_notes.read','finance.credit_notes.post'))"
    )
    op.execute(
        "DELETE FROM permissions WHERE code IN ('finance.credit_notes.create','finance.credit_notes.read','finance.credit_notes.post')"
    )
    op.drop_index("ix_credit_note_lines_tenant_note", table_name="credit_note_lines")
    op.drop_index("ix_credit_notes_tenant_status", table_name="credit_notes")
    op.drop_index("ix_credit_notes_tenant_customer", table_name="credit_notes")
    for table in ("credit_note_lines", "credit_notes"):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")
    op.drop_table("credit_note_lines")
    op.drop_table("credit_notes")

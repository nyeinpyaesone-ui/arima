"""Add permission for audited stock projection reconciliation repair.

Revision ID: 0029_stock_reconciliation_repair
Revises: 0028_ai_provenance
"""

from alembic import op

revision = "0029_stock_reconciliation_repair"
down_revision = "0028_ai_provenance"
branch_labels = None
depends_on = None


def upgrade():
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('60000000-0000-4000-8000-000000000011', 'inventory.stock.reconcile', 'Repair stock balance projections from movement and reservation ledgers')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'inventory.stock.reconcile'")

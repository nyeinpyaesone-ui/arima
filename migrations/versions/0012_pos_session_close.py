"""Add POS session cash reconciliation fields and close permissions."""

import sqlalchemy as sa
from alembic import op

revision = "0012_pos_session_close"
down_revision = "0011_fulfillment_returns"
branch_labels = None
depends_on = None


def upgrade():
    op.add_column("pos_sessions", sa.Column("expected_cash", sa.Numeric(20, 4)))
    op.add_column("pos_sessions", sa.Column("cash_variance", sa.Numeric(20, 4)))
    op.add_column("pos_sessions", sa.Column("close_note", sa.String(500)))
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('92000000-0000-4000-8000-000000000001', 'pos.sessions.close', 'Close POS sessions and reconcile cash'),
        ('92000000-0000-4000-8000-000000000002', 'pos.sessions.reconcile.read', 'Read POS session cash reconciliation'),
        ('92000000-0000-4000-8000-000000000003', 'pos.tenders.accept', 'Accept POS tenders and complete fully paid sales'),
        ('92000000-0000-4000-8000-000000000004', 'pos.cash_movements.create', 'Record POS cash drawer movements')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        """
        DELETE FROM permissions
        WHERE code IN ('pos.sessions.close', 'pos.sessions.reconcile.read', 'pos.tenders.accept', 'pos.cash_movements.create')
        """
    )
    op.drop_column("pos_sessions", "close_note")
    op.drop_column("pos_sessions", "cash_variance")
    op.drop_column("pos_sessions", "expected_cash")

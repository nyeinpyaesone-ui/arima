"""Add POS session variance approval column and permission.

Revision ID: 0044_pos_variance_approval
Revises: 0043_pos_webhook_events
"""

import os

import sqlalchemy as sa
from alembic import op

revision = "0044_pos_variance_approval"
down_revision = "0043_pos_webhook_events"
branch_labels = None
depends_on = None


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError(
            "ARIMA_DB_RUNTIME_USER is required for the POS variance approval migration"
        )
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.add_column(
        "pos_sessions",
        sa.Column(
            "variance_approved",
            sa.Boolean(),
            nullable=False,
            server_default=sa.false(),
        ),
    )
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('91000000-0000-4000-8000-000000000011', 'pos.sessions.variance_approve', 'Approve POS session cash variance')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'pos.sessions.variance_approve'")
    op.drop_column("pos_sessions", "variance_approved")

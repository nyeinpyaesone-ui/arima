"""Persist immutable AI-generated provenance on planning runs.

Revision ID: 0028_ai_provenance
Revises: 0027_idempotency_retention
"""
import sqlalchemy as sa
from alembic import op

revision = "0028_ai_provenance"
down_revision = "0027_idempotency_retention"
branch_labels = None
depends_on = None


def upgrade():
    op.add_column(
        "ai_agent_runs",
        sa.Column(
            "provenance",
            sa.String(32),
            nullable=False,
            server_default=sa.text("'ai_generated'"),
        ),
    )
    op.create_check_constraint(
        "ck_ai_agent_runs_provenance",
        "ai_agent_runs",
        "provenance = 'ai_generated'",
    )


def downgrade():
    op.drop_constraint("ck_ai_agent_runs_provenance", "ai_agent_runs", type_="check")
    op.drop_column("ai_agent_runs", "provenance")

"""Add POS webhook event table for idempotent provider webhook processing.

Revision ID: 0043_pos_webhook_events
Revises: 0042_stock_movement_reversal
"""

import os

from alembic import op
import sqlalchemy as sa
from sqlalchemy.dialects import postgresql

revision = "0043_pos_webhook_events"
down_revision = "0042_stock_movement_reversal"
branch_labels = None
depends_on = None


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError(
            "ARIMA_DB_RUNTIME_USER is required for the POS webhook events migration"
        )
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.create_table(
        "pos_webhook_events",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("provider", sa.String(64), nullable=False),
        sa.Column("event_id", sa.String(128), nullable=False),
        sa.Column("event_type", sa.String(64), nullable=False),
        sa.Column("payload", postgresql.JSONB(as_text_type=True), nullable=False),
        sa.Column("signature", sa.String(255), nullable=True),
        sa.Column("status", sa.String(20), nullable=False, server_default="RECEIVED"),
        sa.Column("processed_at", sa.DateTime(timezone=True)),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_pos_webhook_events_tenant_id"),
        sa.UniqueConstraint(
            "tenant_id", "provider", "event_id", name="uq_pos_webhook_events_provider_event"
        ),
        sa.CheckConstraint(
            "status IN ('RECEIVED', 'PROCESSED', 'FAILED')",
            name="ck_pos_webhook_events_status",
        ),
    )
    op.create_index(
        "ix_pos_webhook_events_tenant",
        "pos_webhook_events",
        ["tenant_id"],
    )
    op.create_index(
        "ix_pos_webhook_events_provider_event",
        "pos_webhook_events",
        ["provider", "event_id"],
    )
    op.execute(
        "ALTER TABLE pos_webhook_events ENABLE ROW LEVEL SECURITY"
    )
    op.execute(
        "ALTER TABLE pos_webhook_events FORCE ROW LEVEL SECURITY"
    )
    op.execute(
        """
        CREATE POLICY tenant_scope_pos_webhook_events ON pos_webhook_events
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
        ('91000000-0000-4000-8000-000000000010', 'pos.webhooks.receive', 'Receive and process payment provider webhooks')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'pos.webhooks.receive'")
    op.execute("DROP POLICY IF EXISTS tenant_scope_pos_webhook_events ON pos_webhook_events")
    op.execute("ALTER TABLE pos_webhook_events NO FORCE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE pos_webhook_events DISABLE ROW LEVEL SECURITY")
    op.drop_index("ix_pos_webhook_events_provider_event", table_name="pos_webhook_events")
    op.drop_index("ix_pos_webhook_events_tenant", table_name="pos_webhook_events")
    op.drop_table("pos_webhook_events")

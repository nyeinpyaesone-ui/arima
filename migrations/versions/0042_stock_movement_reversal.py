"""Add stock movement reversal permission and reversal tracking column.

Revision ID: 0042_stock_movement_reversal
Revises: 0041_credit_notes
"""

import os

from alembic import op
import sqlalchemy as sa
from sqlalchemy.dialects import postgresql

revision = "0042_stock_movement_reversal"
down_revision = "0041_credit_notes"
branch_labels = None
depends_on = None


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError(
            "ARIMA_DB_RUNTIME_USER is required for the stock movement reversal migration"
        )
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    # Add reversed_movement_id self-referencing column to track which movement
    # a reversal compensates, preventing double-reversal of the same movement.
    op.add_column(
        "stock_movements",
        sa.Column(
            "reversed_movement_id",
            postgresql.UUID(as_uuid=True),
            nullable=True,
        ),
    )
    op.create_foreign_key(
        "fk_stock_movements_reversed_movement",
        "stock_movements",
        "stock_movements",
        ["tenant_id", "reversed_movement_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_check_constraint(
        "ck_stock_movements_not_self_reversed",
        "stock_movements",
        "reversed_movement_id IS NULL OR id <> reversed_movement_id",
    )

    # Allow STOCK_MOVEMENT_REVERSAL as a compensating movement type.
    # Drop and recreate the check constraint to add the new type.
    op.execute(
        """
        ALTER TABLE stock_movements
        DROP CONSTRAINT ck_stock_movements_type,
        ADD CONSTRAINT ck_stock_movements_type
        CHECK (
            movement_type IN ('RECEIPT', 'ISSUE', 'ADJUSTMENT_IN',
            'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION', 'STOCK_MOVEMENT_REVERSAL')
        )
        """
    )
    # Drop and recreate the direction/type check constraint to add the
    # STOCK_MOVEMENT_REVERSAL type while keeping the same direction-type
    # correlation rule.
    op.execute(
        """
        ALTER TABLE stock_movements
        DROP CONSTRAINT ck_stock_movements_direction_type,
        ADD CONSTRAINT ck_stock_movements_direction_type
        CHECK (
            (movement_type IN ('RECEIPT', 'ADJUSTMENT_IN', 'STOCK_MOVEMENT_REVERSAL') AND direction = 'IN') OR
            (movement_type IN ('ISSUE', 'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION', 'STOCK_MOVEMENT_REVERSAL') AND direction = 'OUT')
        )
        """
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('60000000-0000-4000-8000-000000000012', 'inventory.stock.reverse', 'Reverse a stock movement by creating a compensating movement')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'inventory.stock.reverse'")
    op.execute(
        """
        ALTER TABLE stock_movements
        DROP CONSTRAINT ck_stock_movements_direction_type,
        ADD CONSTRAINT ck_stock_movements_direction_type
        CHECK (
            (movement_type IN ('RECEIPT', 'ADJUSTMENT_IN') AND direction = 'IN') OR
            (movement_type IN ('ISSUE', 'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION') AND direction = 'OUT')
        )
        """
    )
    op.execute(
        """
        ALTER TABLE stock_movements
        DROP CONSTRAINT ck_stock_movements_type,
        ADD CONSTRAINT ck_stock_movements_type
        CHECK (
            movement_type IN ('RECEIPT', 'ISSUE', 'ADJUSTMENT_IN',
            'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION')
        )
        """
    )
    op.drop_constraint("ck_stock_movements_not_self_reversed", "stock_movements")
    op.drop_constraint("fk_stock_movements_reversed_movement", "stock_movements")
    op.drop_column("stock_movements", "reversed_movement_id")

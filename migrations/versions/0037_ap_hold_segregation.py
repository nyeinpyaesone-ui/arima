"""Separate AP hold placement from hold release with placer accountability.

Revision ID: 0037_ap_hold_segregation
Revises: 0036_ai_least_privilege
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0037_ap_hold_segregation"
down_revision = "0036_ai_least_privilege"
branch_labels = None
depends_on = None


def upgrade():
    op.add_column(
        "supplier_payments",
        sa.Column("hold_by", postgresql.UUID(as_uuid=True), nullable=True),
    )
    op.create_foreign_key(
        "fk_supplier_payments_hold_by_tenant",
        "supplier_payments",
        "users",
        ["tenant_id", "hold_by"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.execute(
        """
        UPDATE permissions
           SET description = 'Place a hold on a supplier payment'
         WHERE code = 'finance.supplier_payments.hold'
        """
    )
    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
          ('96000000-0000-4000-8000-000000000005',
           'finance.supplier_payments.release_hold',
           'Release a hold placed on a supplier payment by another user')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code = 'finance.supplier_payments.release_hold')"
    )
    op.execute(
        "DELETE FROM permissions WHERE code = 'finance.supplier_payments.release_hold'"
    )
    op.execute(
        """
        UPDATE permissions
           SET description = 'Place or release a hold on a supplier payment'
         WHERE code = 'finance.supplier_payments.hold'
        """
    )
    op.execute(
        "ALTER TABLE supplier_payments DROP CONSTRAINT IF EXISTS fk_supplier_payments_hold_by_tenant"
    )
    op.execute("ALTER TABLE supplier_payments DROP COLUMN IF EXISTS hold_by")

"""Add audited recovery permissions for pending non-cash POS tenders."""

from alembic import op

revision = "0021_pos_tender_recovery"
down_revision = "0020_outbox_worker"
branch_labels = None
depends_on = None

PERMISSIONS = (
    (
        "95000000-0000-4000-8000-000000000001",
        "pos.tenders.void",
        "Void a pending non-cash POS tender with a reason",
    ),
    (
        "95000000-0000-4000-8000-000000000002",
        "pos.sales.cancel",
        "Cancel a draft POS sale with a reason",
    ),
)


def upgrade():
    values = ", ".join(
        f"('{identifier}', '{code}', '{description}')"
        for identifier, code, description in PERMISSIONS
    )
    op.execute(
        f"INSERT INTO permissions (id, code, description) VALUES {values} "
        "ON CONFLICT (code) DO NOTHING"
    )


def downgrade():
    codes = ", ".join(f"'{code}'" for _, code, _ in PERMISSIONS)
    op.execute(f"DELETE FROM permissions WHERE code IN ({codes})")

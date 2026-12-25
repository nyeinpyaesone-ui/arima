"""Reference example: customer-segment Alembic migration.

This is a REFERENCE EXAMPLE only, not part of the live Alembic lineage.
tests/test_migration_lineage.py:51 asserts a single head (`0036_ai_least_privilege`),
so this migration must NOT be placed in migrations/versions/. It is kept here
as documentation of the forced-RLS + tenant-scoped grant pattern.

To use as a real migration, copy to migrations/versions/ with a new revision ID
and a single parent (e.g. down_revision = "0036_ai_least_privilege"), export
ARIMA_DB_RUNTIME_USER before upgrading, and test the downgrade.
"""

import os

from alembic import op
import sqlalchemy as sa

revision = "0037_example_customer_segment"
down_revision = "0036_ai_least_privilege"
branch_labels = None
depends_on = None


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER")
    if not runtime_role:
        raise RuntimeError("ARIMA_DB_RUNTIME_USER must be set to apply this migration")
    return runtime_role, op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.create_table(
        "customer_segments",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("tenant_id", sa.Uuid(), nullable=False),
        sa.Column("name", sa.String(length=255), nullable=False),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.text("true")),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.text("now()")),
        sa.PrimaryKeyConstraint("id", name="pk_customer_segments"),
    )
    op.create_index(
        "ix_customer_segments_tenant_id",
        "customer_segments",
        ["tenant_id"],
        unique=False,
    )
    op.create_unique_constraint(
        "uq_customer_segments_tenant_name",
        "customer_segments",
        ["tenant_id", "name"],
    )

    # Forced RLS + tenant-scoped grants, mirroring the ARIMA RLS contract.
    op.execute("ALTER TABLE customer_segments ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE customer_segments FORCE ROW LEVEL SECURITY")
    op.execute(
        "CREATE POLICY customer_segments_tenant_isolation ON customer_segments "
        "USING (tenant_id = current_setting('app.tenant_id', true)::uuid)"
    )
    runtime_role, runtime_role_q = _runtime_identifier()
    op.execute(f"GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE customer_segments TO {runtime_role_q}")


def downgrade():
    _runtime_role, runtime_role_q = _runtime_identifier()
    op.execute(f"REVOKE ALL ON TABLE customer_segments FROM {runtime_role_q}")
    op.execute("DROP POLICY IF EXISTS customer_segments_tenant_isolation ON customer_segments")
    op.drop_table("customer_segments")

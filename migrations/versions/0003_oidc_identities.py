"""Add tenant-scoped external OIDC identities."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0003_oidc_identities"
down_revision = "0002_tenant_rls"
branch_labels = None
depends_on = None


def upgrade():
    op.create_table(
        "user_identities",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("user_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("issuer", sa.String(500), nullable=False),
        sa.Column("subject", sa.String(255), nullable=False),
        sa.Column(
            "created_at",
            sa.DateTime(timezone=True),
            nullable=False,
            server_default=sa.func.now(),
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "user_id"],
            ["users.tenant_id", "users.id"],
            ondelete="CASCADE",
            name="fk_user_identities_tenant_user",
        ),
        sa.UniqueConstraint(
            "tenant_id",
            "issuer",
            "subject",
            name="uq_user_identities_tenant_issuer_subject",
        ),
    )
    op.create_index(
        "ix_user_identities_tenant_user",
        "user_identities",
        ["tenant_id", "user_id"],
    )
    op.execute("ALTER TABLE user_identities ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE user_identities FORCE ROW LEVEL SECURITY")
    op.execute(
        """
        CREATE POLICY tenant_scope_user_identities ON user_identities
        USING (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        WITH CHECK (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        """
    )


def downgrade():
    op.execute("DROP POLICY IF EXISTS tenant_scope_user_identities ON user_identities")
    op.execute("ALTER TABLE user_identities NO FORCE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE user_identities DISABLE ROW LEVEL SECURITY")
    op.drop_index("ix_user_identities_tenant_user", table_name="user_identities")
    op.drop_table("user_identities")

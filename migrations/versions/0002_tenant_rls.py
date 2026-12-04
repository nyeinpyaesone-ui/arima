"""Enable forced tenant isolation and harden audit event immutability."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0002_tenant_rls"
down_revision = "0001_tenant_identity"
branch_labels = None
depends_on = None


TENANT_TABLES = {
    "tenants": "id",
    "users": "tenant_id",
    "roles": "tenant_id",
    "user_roles": "tenant_id",
    "role_permissions": "tenant_id",
    "audit_events": "tenant_id",
    "idempotency_keys": "tenant_id",
}


def upgrade():
    # Role grants must carry tenant identity so RLS can protect the join table too.
    op.add_column(
        "role_permissions",
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=True),
    )
    op.execute(
        """
        UPDATE role_permissions AS rp
        SET tenant_id = roles.tenant_id
        FROM roles
        WHERE roles.id = rp.role_id
        """
    )
    op.alter_column("role_permissions", "tenant_id", nullable=False)
    op.drop_constraint(
        "role_permissions_role_id_fkey", "role_permissions", type_="foreignkey"
    )
    op.create_foreign_key(
        "fk_role_permissions_tenant_role",
        "role_permissions",
        "roles",
        ["tenant_id", "role_id"],
        ["tenant_id", "id"],
        ondelete="CASCADE",
    )

    # An audit actor, when present, must belong to the same tenant as the event.
    op.create_foreign_key(
        "fk_audit_events_tenant_actor_user",
        "audit_events",
        "users",
        ["tenant_id", "actor_user_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )

    for table, tenant_column in TENANT_TABLES.items():
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(
            f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (
                {tenant_column} = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            WITH CHECK (
                {tenant_column} = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            """
        )

    # Prevent ordinary TRUNCATE from bypassing the row-level append-only trigger.
    op.execute(
        """
        CREATE FUNCTION prevent_audit_event_truncate()
        RETURNS trigger AS $$
        BEGIN
            RAISE EXCEPTION 'audit_events are append-only';
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE TRIGGER audit_events_no_truncate
        BEFORE TRUNCATE ON audit_events
        FOR EACH STATEMENT
        EXECUTE FUNCTION prevent_audit_event_truncate()
        """
    )


def downgrade():
    op.execute("DROP TRIGGER IF EXISTS audit_events_no_truncate ON audit_events")
    op.execute("DROP FUNCTION IF EXISTS prevent_audit_event_truncate()")
    for table in TENANT_TABLES:
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")

    op.drop_constraint(
        "fk_audit_events_tenant_actor_user", "audit_events", type_="foreignkey"
    )
    op.drop_constraint(
        "fk_role_permissions_tenant_role", "role_permissions", type_="foreignkey"
    )
    op.drop_column("role_permissions", "tenant_id")
    op.create_foreign_key(
        "role_permissions_role_id_fkey",
        "role_permissions",
        "roles",
        ["role_id"],
        ["id"],
        ondelete="CASCADE",
    )

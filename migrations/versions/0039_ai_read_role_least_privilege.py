"""Create separate AI read role with least-privilege grants for tool execution.

Revision ID: 0039_ai_read_role
Revises: 0038_outbox_dead_letter_replay
"""
import os

from alembic import op

revision = "0039_ai_read_role"
down_revision = "0038_outbox_dead_letter_replay"
branch_labels = None
depends_on = None


def _ai_read_identifier():
    ai_read_role = os.environ.get("ARIMA_DB_AI_READ_USER", "arima_ai_read").strip()
    if not ai_read_role:
        ai_read_role = "arima_ai_read"
    return ai_read_role, op.get_bind().dialect.identifier_preparer.quote(ai_read_role)


def _ai_read_literal(ai_read_role_raw: str) -> str:
    """Return ai_read_role_raw safely escaped as a SQL single-quoted string literal."""
    return "'" + ai_read_role_raw.replace("'", "''") + "'"


def _conditional_sql(ai_read_role_raw: str, ai_read_role: str, statements: list[str]) -> str:
    """Wrap statements in a DO block that only runs if the AI read role exists."""
    execute_lines = "\n".join(
        f"            EXECUTE $exec${stmt}$exec$;" for stmt in statements
    )
    return f"""
    DO $$
    BEGIN
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {_ai_read_literal(ai_read_role_raw)}) THEN
{execute_lines}
        END IF;
    END
    $$;
    """


def upgrade():
    ai_read_role_raw, ai_read_role = _ai_read_identifier()

    # Create the AI read role if it doesn't exist (idempotent using DO block for compatibility)
    op.execute(f"""
        DO $$
        BEGIN
            IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {_ai_read_literal(ai_read_role_raw)}) THEN
                CREATE ROLE {ai_read_role} WITH
                    LOGIN
                    NOSUPERUSER
                    NOCREATEDB
                    NOCREATEROLE
                    NOINHERIT
                    NOBYPASSRLS
                    PASSWORD NULL;
            END IF;
        END
        $$;
    """)

    # Grant least-privilege access (conditional on role existence for idempotency)
    op.execute(
        _conditional_sql(
            ai_read_role_raw,
            ai_read_role,
            [
                f"GRANT USAGE ON SCHEMA public TO {ai_read_role}",
                # Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
                f"GRANT SELECT ON TABLE public.suppliers TO {ai_read_role}",
                f"REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM {ai_read_role}",
                # No other table grants, no sequence/function grants
            ],
        )
    )

    # Ensure forced RLS on suppliers (tenant-owned table)
    op.execute("ALTER TABLE public.suppliers ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.suppliers FORCE ROW LEVEL SECURITY")

    # The AI read role must have NOBYPASSRLS and cannot be a superuser
    # This is enforced by the role creation above; here we just ensure grants are minimal


def downgrade():
    ai_read_role_raw, ai_read_role = _ai_read_identifier()

    # Revoke all schema-level privileges from the AI read role, then restore
    # the pre-0039 state (USAGE on schema + table-SELECT on suppliers with column restrictions), so a
    # rollback leaves the role in its prior least-privilege state rather than
    # with zero access (which would break procurement.search_suppliers).
    op.execute(
        _conditional_sql(
            ai_read_role_raw,
            ai_read_role,
            [
                f"REVOKE ALL ON SCHEMA public FROM {ai_read_role}",
                f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_read_role}",
                f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_read_role}",
                f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_read_role}",
                f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_read_role}",
                f"GRANT USAGE ON SCHEMA public TO {ai_read_role}",
                # Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
                f"GRANT SELECT ON TABLE public.suppliers TO {ai_read_role}",
                f"REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM {ai_read_role}",
            ],
        )
    )
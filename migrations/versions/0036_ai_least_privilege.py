"""Least-privilege database grants for AI tool execution.

Revision ID: 0036_ai_least_privilege
Revises: 0035_ap_payment_controls
"""

import os

from alembic import op

revision = "0036_ai_least_privilege"
down_revision = "0035_ap_payment_controls"
branch_labels = None
depends_on = None


def _ai_identifier():
    ai_role = os.environ.get("ARIMA_DB_AI_USER", "arima_ai").strip()
    if not ai_role:
        ai_role = "arima_ai"
    return ai_role, op.get_bind().dialect.identifier_preparer.quote(ai_role)


def _ai_literal(ai_role_raw: str) -> str:
    """Return ai_role_raw safely escaped as a SQL single-quoted string literal.

    Single quotes are doubled per SQL standard so a role name containing '
    cannot break the rolname comparison inside the DO block.
    """
    return "'" + ai_role_raw.replace("'", "''") + "'"


def _conditional_sql(ai_role_raw: str, ai_role: str, statements: list[str]) -> str:
    """Wrap statements in a DO block that only runs if the AI role exists.

    DDL inside PL/pgSQL must be executed via EXECUTE (dynamic SQL).
    """
    execute_lines = "\n".join(
        f"            EXECUTE $exec${stmt}$exec$;" for stmt in statements
    )
    return f"""
    DO $$
    BEGIN
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {_ai_literal(ai_role_raw)}) THEN
{execute_lines}
        END IF;
    END
    $$;
    """


def upgrade():
    ai_role_raw, ai_role = _ai_identifier()

    # Defense in depth: revoke every schema-level privilege first, then grant
    # only what the AI tool path needs. The arima_ai role itself is created by
    # scripts/db/bootstrap-roles.sql (run before migrations in local bootstrap
    # and CI container setup). All operations are conditional on the role
    # existing, so this migration is safe in environments where bootstrap has
    # not yet created the role.
    op.execute(
        _conditional_sql(
            ai_role_raw,
            ai_role,
            [
                f"REVOKE ALL ON SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}",
                f"GRANT USAGE ON SCHEMA public TO {ai_role}",
                -- Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
                f"GRANT SELECT ON TABLE public.suppliers TO {ai_role}",
                f"REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM {ai_role}",
            ],
        )
    )


def downgrade():
    ai_role_raw, ai_role = _ai_identifier()

    # Revoke all schema-level privileges granted to the AI role, then restore
    # the pre-0036 state (USAGE on schema + table-SELECT on suppliers with column restrictions), so a
    # rollback leaves the role in its prior least-privilege state rather than
    # with zero access (which would break procurement.search_suppliers).
    op.execute(
        _conditional_sql(
            ai_role_raw,
            ai_role,
            [
                f"REVOKE ALL ON SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}",
                f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}",
                f"GRANT USAGE ON SCHEMA public TO {ai_role}",
                -- Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
                f"GRANT SELECT ON TABLE public.suppliers TO {ai_role}",
                f"REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM {ai_role}",
            ],
        )
    )

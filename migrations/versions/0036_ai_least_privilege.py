"""Least-privilege database grants for AI tool execution.

Revision ID: 0036_ai_least_privilege
Revises: 0035_ap_payment_controls

Forward-only for AI role grants: this revision revokes every prior schema,
table, sequence and function privilege from the AI role before granting only
schema USAGE and suppliers column SELECT. Prior grants are not captured, so
the downgrade below is an explicit no-op rather than a lossy reconstruction.
"""

import os
import re

from alembic import op

revision = "0036_ai_least_privilege"
down_revision = "0035_ap_payment_controls"
branch_labels = None
depends_on = None
AI_ROLE_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


def _ai_identifier():
    ai_role = os.environ.get("ARIMA_DB_AI_USER", "arima_ai").strip()
    if not ai_role:
        ai_role = "arima_ai"
    if AI_ROLE_IDENTIFIER.fullmatch(ai_role) is None:
        raise ValueError(
            "ARIMA_DB_AI_USER must match [A-Za-z_][A-Za-z0-9_]*; "
            "refusing to interpolate an unsafe role identifier"
        )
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
                f"GRANT SELECT (id, code, name, is_active) ON TABLE public.suppliers TO {ai_role}",
            ],
        )
    )


def downgrade():
    """Intentionally leave the post-0036 least-privilege AI grants in place.

    The upgrade revoked an unknown prior grant set before granting schema
    USAGE and column SELECT on suppliers, so an exact pre-0036 restoration is
    impossible. This downgrade is an explicit no-op: the AI role keeps its
    least-privilege read access instead of being widened or stripped to zero
    access. Re-grant any environment-specific prior privileges out of band.
    """
    return None

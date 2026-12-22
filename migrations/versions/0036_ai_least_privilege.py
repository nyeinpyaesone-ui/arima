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
        raise RuntimeError("ARIMA_DB_AI_USER is required for the AI least-privilege migration")
    return op.get_bind().dialect.identifier_preparer.quote(ai_role)


def upgrade():
    ai_role = _ai_identifier()

    # Defense in depth: revoke every schema-level privilege first, then grant
    # only what the AI tool path needs. The arima_ai role itself is created by
    # scripts/db/bootstrap-roles.sql (run before migrations in local bootstrap
    # and CI container setup).
    op.execute(f"REVOKE ALL ON SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}")

    # Grant only what the AI tool path needs: schema usage and read-only
    # access to the supplier columns it may query. Tenant scoping is enforced
    # by forced RLS on the suppliers table (migration 0007).
    op.execute(f"GRANT USAGE ON SCHEMA public TO {ai_role}")
    op.execute(
        f"GRANT SELECT (id, code, name, is_active) ON TABLE public.suppliers TO {ai_role}"
    )


def downgrade():
    ai_role = _ai_identifier()

    # Revoke all schema-level privileges granted to the AI role.
    op.execute(f"REVOKE ALL ON SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM {ai_role}")
    op.execute(f"REVOKE ALL ON ALL ROUTINES IN SCHEMA public FROM {ai_role}")

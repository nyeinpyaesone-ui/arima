"""Make AI agent run records append-only and revoke runtime mutation rights.

Revision ID: 0033_ai_agent_run_immutability
Revises: 0032_budget_encumbrance
"""

import sqlalchemy as sa
from alembic import op

revision = "0033_ai_agent_run_immutability"
down_revision = "0032_budget_encumbrance"
branch_labels = None
depends_on = None

TRIGGER_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.prevent_ai_agent_run_mutation()
RETURNS trigger
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, public
AS $$
BEGIN
    RAISE EXCEPTION 'ai_agent_runs are append-only';
END;
$$
"""


def upgrade():
    op.execute(
        TRIGGER_FUNCTION_SQL
    )
    op.execute(
        """
        CREATE TRIGGER ai_agent_runs_append_only
        BEFORE UPDATE OR DELETE ON public.ai_agent_runs
        FOR EACH ROW
        EXECUTE FUNCTION public.prevent_ai_agent_run_mutation()
        """
    )


def downgrade():
    op.execute("DROP TRIGGER IF EXISTS ai_agent_runs_append_only ON public.ai_agent_runs")
    op.execute("DROP FUNCTION IF EXISTS public.prevent_ai_agent_run_mutation()")

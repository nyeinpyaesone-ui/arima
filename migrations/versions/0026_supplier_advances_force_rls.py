"""Force tenant RLS on supplier advance tables.

Revision ID: 0026_supplier_advances_force_rls
Revises: 0025_ai_run_recovery
"""

from alembic import op

revision = "0026_supplier_advances_force_rls"
down_revision = "0025_ai_run_recovery"
branch_labels = None
depends_on = None


def upgrade():
    op.execute("ALTER TABLE public.supplier_advances FORCE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.supplier_advance_allocations FORCE ROW LEVEL SECURITY")


def downgrade():
    op.execute("ALTER TABLE public.supplier_advance_allocations NO FORCE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.supplier_advances NO FORCE ROW LEVEL SECURITY")

"""Add least-privilege SECURITY DEFINER mediators for budget and cycle-count
state transitions.

The runtime ACL contract (grant-runtime-privileges.sql, asserted by
verify-runtime-security.sql) gives the runtime role SELECT+INSERT on the
budget/encumbrance and cycle-count tables and revokes UPDATE/DELETE, with the
grant script documenting that approve/lock and posting/approval are
"mediated". This migration implements those mediators: narrowly granted
SECURITY DEFINER functions that mirror the exact state-transition UPDATEs the
API issues, keep the tenant filter inside the function (plus a transaction-local
tenant context for RLS), and return the number of rows updated. No table
privilege changes; the runtime role still cannot UPDATE or DELETE these tables.
"""

from alembic import op

revision = "0034_budget_cycle_count_mediators"
down_revision = "0033_inventory_cycle_counts"
branch_labels = None
depends_on = None

FUNCTIONS = (
    (
        "arima_budget_approve",
        "uuid, uuid, uuid",
        """
CREATE OR REPLACE FUNCTION public.arima_budget_approve(
    p_tenant_id uuid,
    p_budget_id uuid,
    p_actor uuid
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.budgets
       SET status = 'APPROVED',
           approved_by = p_actor,
           approved_at = now(),
           updated_at = now()
     WHERE tenant_id = p_tenant_id
       AND id = p_budget_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
    (
        "arima_budget_lock",
        "uuid, uuid, uuid",
        """
CREATE OR REPLACE FUNCTION public.arima_budget_lock(
    p_tenant_id uuid,
    p_budget_id uuid,
    p_actor uuid
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.budgets
       SET status = 'LOCKED',
           locked_by = p_actor,
           locked_at = now(),
           updated_at = now()
     WHERE tenant_id = p_tenant_id
       AND id = p_budget_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
    (
        "arima_budget_line_encumber",
        "uuid, uuid, numeric",
        """
CREATE OR REPLACE FUNCTION public.arima_budget_line_encumber(
    p_tenant_id uuid,
    p_budget_line_id uuid,
    p_amount numeric
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    IF p_amount IS NULL OR p_amount < 0 THEN
        RAISE EXCEPTION 'encumbrance amount must be a non-negative numeric';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.budget_lines
       SET encumbered_amount = encumbered_amount + p_amount
     WHERE tenant_id = p_tenant_id
       AND id = p_budget_line_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
    (
        "arima_cycle_count_start",
        "uuid, uuid",
        """
CREATE OR REPLACE FUNCTION public.arima_cycle_count_start(
    p_tenant_id uuid,
    p_cycle_count_id uuid
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.inventory_cycle_counts
       SET status = 'IN_PROGRESS',
           updated_at = now()
     WHERE tenant_id = p_tenant_id
       AND id = p_cycle_count_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
    (
        "arima_cycle_count_approve",
        "uuid, uuid, uuid",
        """
CREATE OR REPLACE FUNCTION public.arima_cycle_count_approve(
    p_tenant_id uuid,
    p_cycle_count_id uuid,
    p_actor uuid
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.inventory_cycle_counts
       SET status = 'APPROVED',
           approved_by = p_actor,
           approved_at = now(),
           updated_at = now()
     WHERE tenant_id = p_tenant_id
       AND id = p_cycle_count_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
    (
        "arima_cycle_count_reject",
        "uuid, uuid",
        """
CREATE OR REPLACE FUNCTION public.arima_cycle_count_reject(
    p_tenant_id uuid,
    p_cycle_count_id uuid
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_rows integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
    UPDATE public.inventory_cycle_counts
       SET status = 'REJECTED',
           updated_at = now()
     WHERE tenant_id = p_tenant_id
       AND id = p_cycle_count_id;
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows;
END;
$$;
""",
    ),
)


def upgrade():
    for name, signature, ddl in FUNCTIONS:
        op.execute(ddl)
        op.execute(f"REVOKE ALL ON FUNCTION public.{name}({signature}) FROM PUBLIC")
        op.execute(f"GRANT EXECUTE ON FUNCTION public.{name}({signature}) TO arima_runtime")


def downgrade():
    for name, signature, _ddl in FUNCTIONS:
        op.execute(f"DROP FUNCTION IF EXISTS public.{name}({signature})")
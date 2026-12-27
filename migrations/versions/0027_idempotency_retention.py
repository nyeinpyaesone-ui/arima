"""Bounded operator-only idempotency retention pruning.

Revision ID: 0027_idempotency_retention
Revises: 0026_supplier_advances_force_rls
"""
import os

from alembic import op

revision = "0027_idempotency_retention"
down_revision = "0026_supplier_advances_force_rls"
branch_labels = None
depends_on = None


FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_prune_idempotency_keys(
    p_tenant_id uuid,
    p_retention interval,
    p_batch_limit integer
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_pruned integer;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    IF p_retention IS NULL OR p_retention < interval '30 days' THEN
        RAISE EXCEPTION 'idempotency retention must be at least 30 days';
    END IF;
    IF p_batch_limit IS NULL OR p_batch_limit < 1 OR p_batch_limit > 1000 THEN
        RAISE EXCEPTION 'idempotency prune batch limit must be between 1 and 1000';
    END IF;

    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);

    WITH doomed AS (
        SELECT k.id
        FROM public.idempotency_keys AS k
        WHERE k.tenant_id = p_tenant_id
          AND k.created_at < now() - p_retention
          AND k.response_status IS NOT NULL
          AND NOT EXISTS (
              SELECT 1
              FROM public.ai_agent_runs AS r
              WHERE r.tenant_id = k.tenant_id
                AND r.idempotency_key_id = k.id
          )
        ORDER BY k.created_at
        LIMIT p_batch_limit
        FOR UPDATE SKIP LOCKED
    )
    DELETE FROM public.idempotency_keys AS k
    USING doomed
    WHERE k.id = doomed.id
      AND k.tenant_id = p_tenant_id;

    GET DIAGNOSTICS v_pruned = ROW_COUNT;
    RETURN v_pruned;
END;
$$
"""


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError("ARIMA_DB_RUNTIME_USER is required for the retention migration")
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.execute(FUNCTION_SQL)
    op.execute(
        "REVOKE ALL ON FUNCTION public.arima_prune_idempotency_keys(uuid, interval, integer) FROM PUBLIC"
    )
    # Runtime requests may insert/update replay evidence but must never delete it.
    op.execute(
        f"REVOKE DELETE ON TABLE public.idempotency_keys FROM {_runtime_identifier()}"
    )


def downgrade():
    runtime_identifier = _runtime_identifier()
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_prune_idempotency_keys(uuid, interval, integer)"
    )
    op.execute(
        f"GRANT DELETE ON TABLE public.idempotency_keys TO {runtime_identifier}"
    )

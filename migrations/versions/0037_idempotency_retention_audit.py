"""Idempotency retention: add dry-run function and audit table.

Revision ID: 0037_idempotency_retention_dry_run_audit
Revises: 0036_ai_least_privilege
"""
import os

from alembic import op

revision = "0037_idempotency_retention_audit"
down_revision = "0036_ai_least_privilege"
branch_labels = None
depends_on = None


AUDIT_TABLE_SQL = """
CREATE TABLE IF NOT EXISTS public.idempotency_prune_audit (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    invoked_at      timestamptz NOT NULL DEFAULT now(),
    invoked_by      text NOT NULL,
    tenant_id       uuid NOT NULL,
    retention       interval NOT NULL,
    batch_limit     integer NOT NULL,
    dry_run         boolean NOT NULL,
    rows_affected   integer NOT NULL,
    error_message   text,
    CONSTRAINT valid_batch_limit CHECK (batch_limit BETWEEN 1 AND 1000),
    CONSTRAINT valid_retention CHECK (retention >= interval '30 days')
);
"""

AUDIT_INDEX_SQL = """
CREATE INDEX IF NOT EXISTS idx_idempotency_prune_audit_tenant_time
    ON public.idempotency_prune_audit (tenant_id, invoked_at DESC);
"""

# New dry-run function (separate name, no overload on original)
DRY_RUN_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_prune_idempotency_keys_dry_run(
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

    SELECT count(*) INTO v_pruned
    FROM public.idempotency_keys AS k
    WHERE k.tenant_id = p_tenant_id
      AND k.created_at < now() - p_retention
      AND k.response_status IS NOT NULL
      AND NOT EXISTS (
          SELECT 1
          FROM public.ai_agent_runs AS r
          WHERE r.tenant_id = k.tenant_id
            AND r.idempotency_key_id = k.id
      );

    RETURN v_pruned;
END;
$$
"""

REVOKE_DRY_RUN_SQL = """
REVOKE ALL ON FUNCTION public.arima_prune_idempotency_keys_dry_run(uuid, interval, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.arima_prune_idempotency_keys_dry_run(uuid, interval, integer) TO arima_outbox_worker;
"""


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError("ARIMA_DB_RUNTIME_USER is required for the retention migration")
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.execute(AUDIT_TABLE_SQL)
    op.execute(AUDIT_INDEX_SQL)

    # Enable forced tenant-scoped RLS on the audit table (required for all tenant-owned tables)
    op.execute("ALTER TABLE public.idempotency_prune_audit ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.idempotency_prune_audit FORCE ROW LEVEL SECURITY")
    op.execute(
        """
        CREATE POLICY tenant_scope_idempotency_prune_audit ON public.idempotency_prune_audit
        USING (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        WITH CHECK (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        """
    )

    # Add dry-run function (new, separate function - no overload on original)
    op.execute(DRY_RUN_FUNCTION_SQL)

    # Revoke/grant
    op.execute(REVOKE_DRY_RUN_SQL)

    # Runtime requests may insert/update replay evidence but must never delete it.
    op.execute(
        f"REVOKE DELETE ON TABLE public.idempotency_keys FROM {_runtime_identifier()}"
    )

    # Runtime must not read audit table (contains operator invocation details)
    op.execute(
        f"REVOKE ALL ON TABLE public.idempotency_prune_audit FROM {_runtime_identifier()}"
    )


def downgrade():
    runtime_identifier = _runtime_identifier()

    # Drop dry-run function
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_prune_idempotency_keys_dry_run(uuid, interval, integer)"
    )

    # Drop RLS policy and disable RLS on audit table
    op.execute("DROP POLICY IF EXISTS tenant_scope_idempotency_prune_audit ON public.idempotency_prune_audit;")
    op.execute("ALTER TABLE public.idempotency_prune_audit NO FORCE ROW LEVEL SECURITY;")
    op.execute("ALTER TABLE public.idempotency_prune_audit DISABLE ROW LEVEL SECURITY;")

    # Drop audit table and index (clean slate for re-upgrade)
    op.execute("DROP INDEX IF EXISTS idx_idempotency_prune_audit_tenant_time;")
    op.execute("DROP TABLE IF EXISTS public.idempotency_prune_audit;")

    # Restore DELETE grant to runtime
    op.execute(
        f"GRANT DELETE ON TABLE public.idempotency_keys TO {runtime_identifier}"
    )
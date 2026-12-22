"""Bounded dead-letter replay with dry-run and audit.

Revision ID: 0038_outbox_dead_letter_replay
Revises: 0037_idempotency_retention_audit
"""
import os

from alembic import op

revision = "0038_outbox_dead_letter_replay"
down_revision = "0037_idempotency_retention_audit"
branch_labels = None
depends_on = None


AUDIT_TABLE_SQL = """
CREATE TABLE IF NOT EXISTS public.outbox_replay_audit (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    invoked_at      timestamptz NOT NULL DEFAULT now(),
    invoked_by      text NOT NULL,
    tenant_id       uuid NOT NULL,
    event_id        uuid NOT NULL,
    dry_run         boolean NOT NULL,
    action          text NOT NULL,  -- 'replay' | 'requeue'
    rows_affected   integer NOT NULL,
    error_message   text,
    replay_token    uuid,  -- for idempotent replay
    reason          text,
    CONSTRAINT valid_action CHECK (action IN ('replay', 'requeue'))
);
"""

AUDIT_INDEX_SQL = """
CREATE INDEX IF NOT EXISTS idx_outbox_replay_audit_tenant_time
    ON public.outbox_replay_audit (tenant_id, invoked_at DESC);
"""

# Dry-run function - reports eligible dead-letter events without mutation
DRY_RUN_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_outbox_dead_letter_dry_run(
    p_tenant_id uuid,
    p_batch_limit integer,
    p_include_expired_leases boolean DEFAULT true
)
RETURNS TABLE (
    event_id uuid,
    event_type text,
    aggregate_type text,
    aggregate_id uuid,
    attempts integer,
    last_error text,
    dead_lettered_at timestamptz,
    lease_expired boolean
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    IF p_batch_limit IS NULL OR p_batch_limit < 1 OR p_batch_limit > 100 THEN
        RAISE EXCEPTION 'dead-letter replay batch limit must be between 1 and 100';
    END IF;

    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);

    RETURN QUERY
    SELECT
        o.id AS event_id,
        o.event_type::text,
        o.aggregate_type::text,
        o.aggregate_id,
        o.attempts,
        o.last_error,
        o.dead_lettered_at,
        (o.lease_expires_at IS NOT NULL AND o.lease_expires_at <= now()) AS lease_expired
    FROM public.integration_outbox AS o
    WHERE o.tenant_id = p_tenant_id
      AND o.dead_lettered_at IS NOT NULL
      AND (p_include_expired_leases OR (o.lease_expires_at IS NULL OR o.lease_expires_at > now()))
    ORDER BY o.dead_lettered_at
    LIMIT p_batch_limit;
END;
$$
"""

# Actual replay function - resets dead-lettered events for redelivery
REPLAY_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_outbox_dead_letter_replay(
    p_tenant_id uuid,
    p_event_id uuid,
    p_replay_token uuid,
    p_reason text,
    p_dry_run boolean DEFAULT false
)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_changed     integer;
    v_invoked_by  text := current_user;
    v_error       text;
    v_dry_run     boolean := p_dry_run;
    v_action      text := 'replay';
BEGIN
    IF p_tenant_id IS NULL OR p_event_id IS NULL OR p_replay_token IS NULL THEN
        RAISE EXCEPTION 'tenant_id, event_id, and replay_token are required';
    END IF;
    IF p_reason IS NULL OR length(trim(p_reason)) = 0 THEN
        RAISE EXCEPTION 'replay reason is required';
    END IF;

    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);

    IF p_dry_run THEN
        -- Dry-run: check if event is eligible for replay
        SELECT 1 INTO v_changed
        FROM public.integration_outbox AS o
        WHERE o.tenant_id = p_tenant_id
          AND o.id = p_event_id
          AND o.dead_lettered_at IS NOT NULL
          AND o.published_at IS NULL
        FOR SHARE;
    ELSE
        -- Actual replay: reset dead-letter state for redelivery
        UPDATE public.integration_outbox AS o
        SET dead_lettered_at = NULL,
            last_error = NULL,
            available_at = now(),
            lease_token = NULL,
            lease_expires_at = NULL,
            attempts = 0
        WHERE o.tenant_id = p_tenant_id
          AND o.id = p_event_id
          AND o.dead_lettered_at IS NOT NULL
          AND o.published_at IS NULL
        RETURNING o.id INTO v_changed;

        GET DIAGNOSTICS v_changed = ROW_COUNT;
    END IF;

    -- Audit log (always recorded)
    INSERT INTO public.outbox_replay_audit (
        invoked_by, tenant_id, event_id, dry_run, action, rows_affected, replay_token, reason, error_message
    ) VALUES (
        v_invoked_by, p_tenant_id, p_event_id, v_dry_run, v_action,
        CASE WHEN v_changed IS NOT NULL THEN v_changed ELSE 0 END,
        p_replay_token, p_reason, v_error
    );

    RETURN CASE WHEN v_changed IS NOT NULL THEN v_changed > 0 ELSE false END;

EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_error = MESSAGE_TEXT;
    INSERT INTO public.outbox_replay_audit (
        invoked_by, tenant_id, event_id, dry_run, action, rows_affected, replay_token, reason, error_message
    ) VALUES (
        v_invoked_by, p_tenant_id, p_event_id, v_dry_run, v_action,
        0, p_replay_token, p_reason, v_error
    );
    RAISE;
END;
$$
"""

# Batch replay function - replays multiple dead-lettered events
BATCH_REPLAY_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.arima_outbox_dead_letter_batch_replay(
    p_tenant_id uuid,
    p_batch_limit integer,
    p_replay_token uuid,
    p_reason text,
    p_dry_run boolean DEFAULT false
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_pruned      integer := 0;
    v_invoked_by  text := current_user;
    v_error       text;
    v_dry_run     boolean := p_dry_run;
    v_action      text := 'replay';
    v_event_id    uuid;
BEGIN
    IF p_tenant_id IS NULL THEN
        RAISE EXCEPTION 'tenant_id is required';
    END IF;
    IF p_batch_limit IS NULL OR p_batch_limit < 1 OR p_batch_limit > 100 THEN
        RAISE EXCEPTION 'dead-letter batch replay limit must be between 1 and 100';
    END IF;
    IF p_replay_token IS NULL THEN
        RAISE EXCEPTION 'replay_token is required';
    END IF;
    IF p_reason IS NULL OR length(trim(p_reason)) = 0 THEN
        RAISE EXCEPTION 'replay reason is required';
    END IF;

    PERFORM set_config('app.tenant_id', p_tenant_id::text, true);

    IF p_dry_run THEN
        -- Dry-run: count eligible events
        SELECT count(*) INTO v_pruned
        FROM public.integration_outbox AS o
        WHERE o.tenant_id = p_tenant_id
          AND o.dead_lettered_at IS NOT NULL
          AND o.published_at IS NULL;
    ELSE
        -- Actual batch replay
        WITH eligible AS (
            SELECT o.id
            FROM public.integration_outbox AS o
            WHERE o.tenant_id = p_tenant_id
              AND o.dead_lettered_at IS NOT NULL
              AND o.published_at IS NULL
            ORDER BY o.dead_lettered_at
            LIMIT p_batch_limit
            FOR UPDATE SKIP LOCKED
        )
        UPDATE public.integration_outbox AS o
        SET dead_lettered_at = NULL,
            last_error = NULL,
            available_at = now(),
            lease_token = NULL,
            lease_expires_at = NULL,
            attempts = 0
        FROM eligible AS e
        WHERE o.id = e.id AND o.tenant_id = p_tenant_id;

        GET DIAGNOSTICS v_pruned = ROW_COUNT;
    END IF;

    -- Audit log
    INSERT INTO public.outbox_replay_audit (
        invoked_by, tenant_id, event_id, dry_run, action, rows_affected, replay_token, reason, error_message
    ) VALUES (
        v_invoked_by, p_tenant_id, NULL, v_dry_run, v_action,
        v_pruned, p_replay_token, p_reason, v_error
    );

    RETURN v_pruned;

EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS v_error = MESSAGE_TEXT;
    INSERT INTO public.outbox_replay_audit (
        invoked_by, tenant_id, event_id, dry_run, action, rows_affected, replay_token, reason, error_message
    ) VALUES (
        v_invoked_by, p_tenant_id, NULL, v_dry_run, v_action,
        0, p_replay_token, p_reason, v_error
    );
    RAISE;
END;
$$
"""

REVOKE_SQL = """
REVOKE ALL ON FUNCTION public.arima_outbox_dead_letter_dry_run(uuid, integer, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.arima_outbox_dead_letter_dry_run(uuid, integer, boolean) TO arima_outbox_worker;

REVOKE ALL ON FUNCTION public.arima_outbox_dead_letter_replay(uuid, uuid, uuid, text, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.arima_outbox_dead_letter_replay(uuid, uuid, uuid, text, boolean) TO arima_outbox_worker;

REVOKE ALL ON FUNCTION public.arima_outbox_dead_letter_batch_replay(uuid, integer, uuid, text, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.arima_outbox_dead_letter_batch_replay(uuid, integer, uuid, text, boolean) TO arima_outbox_worker;
"""


def _runtime_identifier():
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError("ARIMA_DB_RUNTIME_USER is required for the outbox replay migration")
    return op.get_bind().dialect.identifier_preparer.quote(runtime_role)


def upgrade():
    op.execute(AUDIT_TABLE_SQL)
    op.execute(AUDIT_INDEX_SQL)

    # Enable forced tenant-scoped RLS on the audit table (required for all tenant-owned tables)
    op.execute("ALTER TABLE public.outbox_replay_audit ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.outbox_replay_audit FORCE ROW LEVEL SECURITY")
    op.execute(
        """
        CREATE POLICY tenant_scope_outbox_replay_audit ON public.outbox_replay_audit
        USING (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        WITH CHECK (
            tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
        )
        """
    )

    # Add dry-run, single replay, and batch replay functions
    op.execute(DRY_RUN_FUNCTION_SQL)
    op.execute(REPLAY_FUNCTION_SQL)
    op.execute(BATCH_REPLAY_FUNCTION_SQL)

    # Revoke/grant
    op.execute(REVOKE_SQL)

    # Runtime must not read audit table (contains operator invocation details)
    runtime_identifier = _runtime_identifier()
    op.execute(
        f"REVOKE ALL ON TABLE public.outbox_replay_audit FROM {runtime_identifier}"
    )


def downgrade():
    runtime_identifier = _runtime_identifier()

    # Restore runtime access BEFORE dropping table
    op.execute(
        f"GRANT ALL ON TABLE public.outbox_replay_audit TO {runtime_identifier}"
    )

    # Drop replay functions
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_outbox_dead_letter_batch_replay(uuid, integer, uuid, text, boolean)"
    )
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_outbox_dead_letter_replay(uuid, uuid, uuid, text, boolean)"
    )
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_outbox_dead_letter_dry_run(uuid, integer, boolean)"
    )

    # Drop RLS policy and disable RLS on audit table
    op.execute("DROP POLICY IF EXISTS tenant_scope_outbox_replay_audit ON public.outbox_replay_audit;")
    op.execute("ALTER TABLE public.outbox_replay_audit NO FORCE ROW LEVEL SECURITY;")
    op.execute("ALTER TABLE public.outbox_replay_audit DISABLE ROW LEVEL SECURITY;")

    # Drop audit table and index
    op.execute("DROP INDEX IF EXISTS idx_outbox_replay_audit_tenant_time;")
    op.execute("DROP TABLE IF EXISTS public.outbox_replay_audit;")
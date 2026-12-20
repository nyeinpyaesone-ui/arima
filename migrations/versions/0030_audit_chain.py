"""Add request correlation and per-tenant hash chaining to audit events.

Revision ID: 0030_audit_chain
Revises: 0029_stock_reconciliation_repair
"""

import sqlalchemy as sa
from alembic import op

revision = "0030_audit_chain"
down_revision = "0029_stock_reconciliation_repair"
branch_labels = None
depends_on = None


REQUEST_ID_MAX_LEN = 128
GENESIS_HASH = "0" * 64


TRIGGER_FUNCTION_SQL = """
CREATE OR REPLACE FUNCTION public.set_audit_event_chain()
RETURNS trigger
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_sequence bigint;
    v_previous_hash text;
    v_payload text;
BEGIN
    NEW.request_id := COALESCE(NULLIF(btrim(NEW.request_id), ''), 'system');
    IF char_length(NEW.request_id) > 128 THEN
        RAISE EXCEPTION 'audit request_id exceeds 128 characters';
    END IF;
    NEW.occurred_at := COALESCE(NEW.occurred_at, clock_timestamp());

    PERFORM pg_advisory_xact_lock(
        hashtextextended('arima.audit.chain:' || NEW.tenant_id::text, 0)
    );

    SELECT a.chain_seq, a.event_hash
      INTO v_sequence, v_previous_hash
      FROM public.audit_events AS a
     WHERE a.tenant_id = NEW.tenant_id
     ORDER BY a.chain_seq DESC
     LIMIT 1;

    IF v_sequence IS NULL THEN
        v_sequence := 1;
        v_previous_hash := repeat('0', 64);
    ELSE
        v_sequence := v_sequence + 1;
    END IF;

    NEW.chain_seq := v_sequence;
    NEW.prev_hash := v_previous_hash;
    v_payload := jsonb_build_array(
        NEW.prev_hash,
        NEW.chain_seq,
        NEW.tenant_id::text,
        COALESCE(NEW.actor_user_id::text, ''),
        NEW.action,
        NEW.entity_type,
        NEW.entity_id,
        NEW.request_id,
        NEW.event_data::jsonb,
        to_char(NEW.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )::text;
    NEW.event_hash := encode(sha256(convert_to(v_payload, 'UTF8')), 'hex');
    RETURN NEW;
END;
$$
"""


def upgrade():
    op.add_column(
        "audit_events",
        sa.Column("request_id", sa.String(REQUEST_ID_MAX_LEN), nullable=True),
    )
    op.add_column("audit_events", sa.Column("chain_seq", sa.BigInteger(), nullable=True))
    op.add_column("audit_events", sa.Column("prev_hash", sa.String(64), nullable=True))
    op.add_column("audit_events", sa.Column("event_hash", sa.String(64), nullable=True))

    # Existing rows have no trustworthy request correlation; label and chain them
    # deterministically before new inserts are governed by the trigger. The
    # migration owner is subject to FORCE RLS, so temporarily allow it to read
    # all tenants while backfilling.
    op.execute("ALTER TABLE public.audit_events NO FORCE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.audit_events DISABLE TRIGGER audit_events_append_only")
    op.execute(
        """
        DO $$
        DECLARE
            v_tenant uuid;
            v_sequence bigint;
            v_previous_hash text;
            v_hash text;
            r record;
        BEGIN
            FOR v_tenant IN
                SELECT DISTINCT tenant_id FROM public.audit_events
            LOOP
                v_sequence := 0;
                v_previous_hash := repeat('0', 64);
                FOR r IN
                    SELECT id, actor_user_id, action, entity_type, entity_id,
                           event_data, occurred_at
                      FROM public.audit_events
                     WHERE tenant_id = v_tenant
                     ORDER BY occurred_at, id
                LOOP
                    v_sequence := v_sequence + 1;
                    v_hash := encode(
                        sha256(
                            convert_to(
                                jsonb_build_array(
                                    v_previous_hash,
                                    v_sequence,
                                    v_tenant::text,
                                    COALESCE(r.actor_user_id::text, ''),
                                    r.action,
                                    r.entity_type,
                                    r.entity_id,
                                    'legacy',
                                    r.event_data::jsonb,
                                    to_char(
                                        r.occurred_at AT TIME ZONE 'UTC',
                                        'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'
                                    )
                                )::text,
                                'UTF8'
                            )
                        ),
                        'hex'
                    );
                    UPDATE public.audit_events
                       SET request_id = 'legacy',
                           chain_seq = v_sequence,
                           prev_hash = v_previous_hash,
                           event_hash = v_hash
                     WHERE id = r.id;
                    v_previous_hash := v_hash;
                END LOOP;
            END LOOP;
        END;
        $$;
        """
    )
    op.execute("ALTER TABLE public.audit_events ENABLE TRIGGER audit_events_append_only")
    op.execute("ALTER TABLE public.audit_events FORCE ROW LEVEL SECURITY")

    op.alter_column(
        "audit_events",
        "request_id",
        existing_type=sa.String(REQUEST_ID_MAX_LEN),
        nullable=False,
        server_default=sa.text("'system'"),
    )
    op.alter_column(
        "audit_events",
        "chain_seq",
        existing_type=sa.BigInteger(),
        nullable=False,
    )
    op.alter_column(
        "audit_events",
        "prev_hash",
        existing_type=sa.String(64),
        nullable=False,
    )
    op.alter_column(
        "audit_events",
        "event_hash",
        existing_type=sa.String(64),
        nullable=False,
    )

    op.create_check_constraint(
        "ck_audit_events_request_id_len",
        "audit_events",
        f"char_length(request_id) BETWEEN 1 AND {REQUEST_ID_MAX_LEN}",
    )
    op.create_check_constraint(
        "ck_audit_events_chain_seq_positive",
        "audit_events",
        "chain_seq > 0",
    )
    op.create_check_constraint(
        "ck_audit_events_prev_hash_hex",
        "audit_events",
        "prev_hash ~ '^[0-9a-f]{64}$'",
    )
    op.create_check_constraint(
        "ck_audit_events_event_hash_hex",
        "audit_events",
        "event_hash ~ '^[0-9a-f]{64}$'",
    )
    op.create_unique_constraint(
        "uq_audit_events_tenant_chain",
        "audit_events",
        ["tenant_id", "chain_seq"],
    )

    op.execute(TRIGGER_FUNCTION_SQL)
    op.execute(
        """
        CREATE TRIGGER audit_events_chain_guard
        BEFORE INSERT ON public.audit_events
        FOR EACH ROW
        EXECUTE FUNCTION public.set_audit_event_chain()
        """
    )


def downgrade():
    op.execute("DROP TRIGGER IF EXISTS audit_events_chain_guard ON public.audit_events")
    op.execute("DROP FUNCTION IF EXISTS public.set_audit_event_chain()")
    op.drop_constraint("uq_audit_events_tenant_chain", "audit_events", type_="unique")
    op.drop_constraint("ck_audit_events_event_hash_hex", "audit_events", type_="check")
    op.drop_constraint("ck_audit_events_prev_hash_hex", "audit_events", type_="check")
    op.drop_constraint("ck_audit_events_chain_seq_positive", "audit_events", type_="check")
    op.drop_constraint("ck_audit_events_request_id_len", "audit_events", type_="check")
    op.drop_column("audit_events", "event_hash")
    op.drop_column("audit_events", "prev_hash")
    op.drop_column("audit_events", "chain_seq")
    op.drop_column("audit_events", "request_id")

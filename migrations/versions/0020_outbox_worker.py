"""Add a least-privilege leased PostgreSQL outbox worker API."""

import os

from alembic import op

revision = "0020_outbox_worker"
down_revision = "0019_fin_posting_guard"
branch_labels = None
depends_on = None


def upgrade():
    # The dedicated LOGIN role is provisioned by the database bootstrap before
    # migrations. It is NOBYPASSRLS and receives EXECUTE on these functions only.
    op.execute("""
        ALTER TABLE integration_outbox
            ADD COLUMN lease_token uuid,
            ADD COLUMN lease_expires_at timestamptz,
            ADD COLUMN dead_lettered_at timestamptz;
        CREATE INDEX ix_outbox_leaseable
            ON integration_outbox (tenant_id, available_at, occurred_at, id)
            WHERE published_at IS NULL AND dead_lettered_at IS NULL;
        CREATE TABLE integration_outbox_tenants (
            tenant_id uuid PRIMARY KEY
        );
        REVOKE ALL ON integration_outbox_tenants FROM PUBLIC;

        CREATE FUNCTION arima_register_outbox_tenant()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
        BEGIN
            INSERT INTO public.integration_outbox_tenants (tenant_id)
            VALUES (NEW.tenant_id)
            ON CONFLICT (tenant_id) DO NOTHING;
            RETURN NEW;
        END;
        $$;
        REVOKE ALL ON FUNCTION arima_register_outbox_tenant() FROM PUBLIC;
        CREATE TRIGGER integration_outbox_register_tenant
            AFTER INSERT ON integration_outbox
            FOR EACH ROW EXECUTE FUNCTION arima_register_outbox_tenant();

        CREATE FUNCTION arima_outbox_tenant_ids()
        RETURNS TABLE (tenant_id uuid)
        LANGUAGE sql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
            SELECT t.tenant_id
            FROM public.integration_outbox_tenants AS t
            ORDER BY t.tenant_id
        $$;
        REVOKE ALL ON FUNCTION arima_outbox_tenant_ids() FROM PUBLIC;
        GRANT EXECUTE ON FUNCTION arima_outbox_tenant_ids() TO arima_outbox_worker;

        CREATE FUNCTION arima_outbox_claim(
            p_tenant_id uuid,
            p_limit integer,
            p_lease_seconds integer,
            p_max_attempts integer
        )
        RETURNS TABLE (
            id uuid,
            tenant_id uuid,
            event_type text,
            aggregate_type text,
            aggregate_id uuid,
            payload jsonb,
            occurred_at text,
            attempts integer,
            lease_token uuid
        )
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
        BEGIN
            IF p_tenant_id IS NULL OR p_limit IS NULL OR p_limit < 1 OR p_limit > 100
               OR p_lease_seconds IS NULL OR p_lease_seconds < 15 OR p_lease_seconds > 900
               OR p_max_attempts IS NULL OR p_max_attempts < 1 OR p_max_attempts > 20 THEN
                RAISE EXCEPTION 'invalid outbox claim parameters';
            END IF;

            PERFORM set_config('app.tenant_id', p_tenant_id::text, true);

            UPDATE public.integration_outbox AS o
            SET dead_lettered_at = now(),
                lease_token = NULL,
                lease_expires_at = NULL,
                last_error = COALESCE(o.last_error, 'delivery attempt limit exceeded')
            WHERE o.tenant_id = p_tenant_id
              AND o.published_at IS NULL
              AND o.dead_lettered_at IS NULL
              AND o.attempts >= p_max_attempts
              AND o.available_at <= now()
              AND (o.lease_expires_at IS NULL OR o.lease_expires_at <= now());

            RETURN QUERY
            WITH candidates AS (
                SELECT o.id
                FROM public.integration_outbox AS o
                WHERE o.tenant_id = p_tenant_id
                  AND o.published_at IS NULL
                  AND o.dead_lettered_at IS NULL
                  AND o.attempts < p_max_attempts
                  AND o.available_at <= now()
                  AND (o.lease_expires_at IS NULL OR o.lease_expires_at <= now())
                ORDER BY o.available_at, o.occurred_at, o.id
                FOR UPDATE SKIP LOCKED
                LIMIT p_limit
            )
            UPDATE public.integration_outbox AS o
            SET lease_token = gen_random_uuid(),
                lease_expires_at = now() + make_interval(secs => p_lease_seconds),
                attempts = o.attempts + 1
            FROM candidates AS c
            WHERE o.id = c.id AND o.tenant_id = p_tenant_id
            RETURNING o.id, o.tenant_id, o.event_type::text, o.aggregate_type::text,
                      o.aggregate_id, o.payload, o.occurred_at::text, o.attempts, o.lease_token;
        END;
        $$;
        REVOKE ALL ON FUNCTION arima_outbox_claim(uuid, integer, integer, integer) FROM PUBLIC;
        GRANT EXECUTE ON FUNCTION arima_outbox_claim(uuid, integer, integer, integer)
            TO arima_outbox_worker;

        CREATE FUNCTION arima_outbox_ack(
            p_tenant_id uuid,
            p_event_id uuid,
            p_lease_token uuid
        )
        RETURNS boolean
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
        DECLARE changed integer;
        BEGIN
            PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
            UPDATE public.integration_outbox AS o
            SET published_at = now(), lease_token = NULL,
                lease_expires_at = NULL, last_error = NULL
            WHERE o.tenant_id = p_tenant_id
              AND o.id = p_event_id
              AND o.published_at IS NULL
              AND o.dead_lettered_at IS NULL
              AND o.lease_token = p_lease_token
              AND o.lease_expires_at > now();
            GET DIAGNOSTICS changed = ROW_COUNT;
            RETURN changed = 1;
        END;
        $$;
        REVOKE ALL ON FUNCTION arima_outbox_ack(uuid, uuid, uuid) FROM PUBLIC;
        GRANT EXECUTE ON FUNCTION arima_outbox_ack(uuid, uuid, uuid) TO arima_outbox_worker;

        CREATE FUNCTION arima_outbox_fail(
            p_tenant_id uuid,
            p_event_id uuid,
            p_lease_token uuid,
            p_error text,
            p_max_attempts integer,
            p_base_delay_seconds integer,
            p_max_delay_seconds integer
        )
        RETURNS boolean
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
        DECLARE changed integer;
        BEGIN
            IF p_tenant_id IS NULL OR p_event_id IS NULL OR p_lease_token IS NULL
               OR p_max_attempts IS NULL OR p_base_delay_seconds IS NULL OR p_max_delay_seconds IS NULL
               OR p_max_attempts < 1 OR p_max_attempts > 20
               OR p_base_delay_seconds < 1 OR p_base_delay_seconds > 300
               OR p_max_delay_seconds < p_base_delay_seconds
               OR p_max_delay_seconds > 86400 THEN
                RAISE EXCEPTION 'invalid outbox retry parameters';
            END IF;
            PERFORM set_config('app.tenant_id', p_tenant_id::text, true);
            UPDATE public.integration_outbox AS o
            SET last_error = left(COALESCE(p_error, 'delivery failed'), 1000),
                dead_lettered_at = CASE
                    WHEN o.attempts >= p_max_attempts THEN now()
                    ELSE NULL
                END,
                available_at = CASE
                    WHEN o.attempts >= p_max_attempts THEN o.available_at
                    ELSE now() + make_interval(secs =>
                        LEAST(
                            p_max_delay_seconds::numeric,
                            p_base_delay_seconds::numeric
                                * power(2::numeric, LEAST(o.attempts - 1, 20))
                        )::integer
                    )
                END,
                lease_token = NULL,
                lease_expires_at = NULL
            WHERE o.tenant_id = p_tenant_id
              AND o.id = p_event_id
              AND o.published_at IS NULL
              AND o.dead_lettered_at IS NULL
              AND o.lease_token = p_lease_token
              AND o.lease_expires_at > now();
            GET DIAGNOSTICS changed = ROW_COUNT;
            RETURN changed = 1;
        END;
        $$;
        REVOKE ALL ON FUNCTION arima_outbox_fail(uuid, uuid, uuid, text, integer, integer, integer)
            FROM PUBLIC;
        GRANT EXECUTE ON FUNCTION arima_outbox_fail(uuid, uuid, uuid, text, integer, integer, integer)
            TO arima_outbox_worker;

        CREATE FUNCTION arima_outbox_metrics()
        RETURNS TABLE (
            pending_count bigint,
            dead_letter_count bigint,
            expired_lease_count bigint,
            oldest_pending_seconds double precision,
            attempts_total bigint
        )
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public
        AS $$
        DECLARE
            v_tenant_id uuid;
            v_pending bigint;
            v_dead bigint;
            v_expired bigint;
            v_oldest double precision;
            v_attempts bigint;
        BEGIN
            pending_count := 0;
            dead_letter_count := 0;
            expired_lease_count := 0;
            oldest_pending_seconds := 0;
            attempts_total := 0;

            FOR v_tenant_id IN
                SELECT t.tenant_id FROM public.integration_outbox_tenants AS t
            LOOP
                PERFORM set_config('app.tenant_id', v_tenant_id::text, true);
                SELECT
                    count(*) FILTER (
                        WHERE o.published_at IS NULL AND o.dead_lettered_at IS NULL
                    ),
                    count(*) FILTER (WHERE o.dead_lettered_at IS NOT NULL),
                    count(*) FILTER (
                        WHERE o.published_at IS NULL AND o.dead_lettered_at IS NULL
                          AND o.lease_expires_at IS NOT NULL AND o.lease_expires_at <= now()
                    ),
                    COALESCE(
                        EXTRACT(EPOCH FROM now() - (min(o.occurred_at) FILTER (
                            WHERE o.published_at IS NULL AND o.dead_lettered_at IS NULL
                        ))),
                        0
                    )::double precision,
                    COALESCE(sum(o.attempts), 0)::bigint
                INTO v_pending, v_dead, v_expired, v_oldest, v_attempts
                FROM public.integration_outbox AS o
                WHERE o.tenant_id = v_tenant_id;

                pending_count := pending_count + v_pending;
                dead_letter_count := dead_letter_count + v_dead;
                expired_lease_count := expired_lease_count + v_expired;
                oldest_pending_seconds := GREATEST(oldest_pending_seconds, v_oldest);
                attempts_total := attempts_total + v_attempts;
            END LOOP;
            RETURN NEXT;
        END;
        $$;
        REVOKE ALL ON FUNCTION arima_outbox_metrics() FROM PUBLIC;
        GRANT EXECUTE ON FUNCTION arima_outbox_metrics() TO arima_outbox_worker;
    """)
    runtime_role = os.environ.get("ARIMA_DB_RUNTIME_USER", "").strip()
    if not runtime_role:
        raise RuntimeError("ARIMA_DB_RUNTIME_USER is required for the outbox migration")

    runtime_identifier = op.get_bind().dialect.identifier_preparer.quote(runtime_role)
    op.execute(
        f"REVOKE ALL ON TABLE public.integration_outbox_tenants "
        f"FROM {runtime_identifier}, arima_outbox_worker"
    )

    # The migration role must own the outbox table. Temporarily removing FORCE
    # is safe only inside this transactional migration while the exclusive lock
    # prevents concurrent access. RLS remains enabled and FORCE is restored
    # before the migration commits.
    op.execute("LOCK TABLE public.integration_outbox IN ACCESS EXCLUSIVE MODE")
    op.execute("""
        DO $$
        BEGIN
            IF NOT EXISTS (
                SELECT 1
                FROM pg_catalog.pg_class AS c
                JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace
                JOIN pg_catalog.pg_roles AS r ON r.oid = c.relowner
                WHERE n.nspname = 'public'
                  AND c.relname = 'integration_outbox'
                  AND r.rolname = current_user
            ) THEN
                RAISE EXCEPTION
                    'migration principal must own public.integration_outbox';
            END IF;
        END;
        $$
    """)
    op.execute("ALTER TABLE public.integration_outbox NO FORCE ROW LEVEL SECURITY")
    op.execute("""
        INSERT INTO public.integration_outbox_tenants (tenant_id)
        SELECT DISTINCT tenant_id
        FROM public.integration_outbox
        ON CONFLICT (tenant_id) DO NOTHING
    """)
    op.execute("""
        DO $$
        BEGIN
            IF EXISTS (
                SELECT tenant_id FROM public.integration_outbox
                EXCEPT
                SELECT tenant_id FROM public.integration_outbox_tenants
            ) THEN
                RAISE EXCEPTION 'outbox tenant registry backfill incomplete';
            END IF;
        END;
        $$
    """)
    op.execute("ALTER TABLE public.integration_outbox FORCE ROW LEVEL SECURITY")
    op.execute("""
        INSERT INTO permissions (id, code, description)
        VALUES ('20000000-0000-4000-8000-000000000001',
                'integrations.outbox.reconcile',
                'Requeue a dead-lettered integration event')
        ON CONFLICT (code) DO NOTHING
    """)


def downgrade():
    op.execute("DELETE FROM permissions WHERE code = 'integrations.outbox.reconcile'")
    op.execute("DROP TRIGGER IF EXISTS integration_outbox_register_tenant ON integration_outbox")
    op.execute("DROP FUNCTION IF EXISTS arima_register_outbox_tenant()")
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_fail(uuid, uuid, uuid, text, integer, integer, integer)")
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_ack(uuid, uuid, uuid)")
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_claim(uuid, integer, integer, integer)")
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_metrics()")
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_tenant_ids()")
    op.execute("DROP TABLE IF EXISTS integration_outbox_tenants")
    op.drop_index("ix_outbox_leaseable", table_name="integration_outbox")
    op.drop_column("integration_outbox", "dead_lettered_at")
    op.drop_column("integration_outbox", "lease_expires_at")
    op.drop_column("integration_outbox", "lease_token")

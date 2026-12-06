"""Add a least-privilege leased PostgreSQL outbox worker API."""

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
        REVOKE ALL ON integration_outbox_tenants FROM arima_runtime, arima_outbox_worker;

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
            RETURNING o.id, o.tenant_id, o.event_type, o.aggregate_type,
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
    """)
    op.execute("""
        INSERT INTO integration_outbox_tenants (tenant_id)
        SELECT DISTINCT tenant_id FROM integration_outbox
        ON CONFLICT (tenant_id) DO NOTHING
    """)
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
    op.execute("DROP FUNCTION IF EXISTS arima_outbox_tenant_ids()")
    op.execute("DROP TABLE IF EXISTS integration_outbox_tenants")
    op.drop_index("ix_outbox_leaseable", table_name="integration_outbox")
    op.drop_column("integration_outbox", "dead_lettered_at")
    op.drop_column("integration_outbox", "lease_expires_at")
    op.drop_column("integration_outbox", "lease_token")

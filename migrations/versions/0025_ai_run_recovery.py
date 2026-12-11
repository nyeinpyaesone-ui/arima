"""Link AI runs to idempotency records and recover interrupted requests."""

import sqlalchemy as sa
from alembic import op

revision = "0025_ai_run_recovery"
down_revision = "0024_ai_agent_runs"
branch_labels = None
depends_on = None


def upgrade():
    op.add_column(
        "ai_agent_runs",
        sa.Column("idempotency_key_id", sa.Uuid(), nullable=True),
    )
    op.create_unique_constraint(
        "uq_idempotency_tenant_id",
        "idempotency_keys",
        ["tenant_id", "id"],
    )
    op.create_foreign_key(
        "fk_ai_agent_runs_tenant_idempotency_key",
        "ai_agent_runs",
        "idempotency_keys",
        ["tenant_id", "idempotency_key_id"],
        ["tenant_id", "id"],
        ondelete="RESTRICT",
    )
    op.create_unique_constraint(
        "uq_ai_agent_runs_idempotency_key",
        "ai_agent_runs",
        ["idempotency_key_id"],
    )
    op.create_index(
        "ix_ai_agent_runs_processing_age",
        "ai_agent_runs",
        ["tenant_id", "created_at"],
        postgresql_where=sa.text("status = 'PROCESSING'"),
    )
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_ai_agent_run()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'AI agent run history cannot be deleted';
            END IF;
            IF TG_OP = 'INSERT' THEN
                IF NEW.status <> 'PROCESSING'
                   OR NEW.idempotency_key_id IS NULL
                   OR NEW.result_text IS NOT NULL
                   OR NEW.error_code IS NOT NULL
                   OR NEW.completed_at IS NOT NULL
                   OR NEW.proposals <> '[]'::jsonb
                   OR NEW.tools_used <> '[]'::jsonb THEN
                    RAISE EXCEPTION 'AI runs must begin in PROCESSING state';
                END IF;
                RETURN NEW;
            END IF;
            IF ROW(NEW.id,NEW.tenant_id,NEW.created_by,NEW.provider,NEW.model,
                   NEW.request_hash,NEW.idempotency_key_id,NEW.created_at)
               IS DISTINCT FROM
               ROW(OLD.id,OLD.tenant_id,OLD.created_by,OLD.provider,OLD.model,
                   OLD.request_hash,OLD.idempotency_key_id,OLD.created_at)
               OR OLD.status <> 'PROCESSING'
               OR NEW.status NOT IN ('COMPLETED','FAILED') THEN
                RAISE EXCEPTION 'AI run identity is immutable and only PROCESSING may finish';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )


def downgrade():
    op.execute("DROP INDEX IF EXISTS ix_ai_agent_runs_processing_age")
    op.drop_constraint("uq_ai_agent_runs_idempotency_key", "ai_agent_runs", type_="unique")
    op.drop_constraint("fk_ai_agent_runs_tenant_idempotency_key", "ai_agent_runs", type_="foreignkey")
    op.drop_constraint("uq_idempotency_tenant_id", "idempotency_keys", type_="unique")
    op.drop_column("ai_agent_runs", "idempotency_key_id")
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_ai_agent_run()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'AI agent run history cannot be deleted';
            END IF;
            IF TG_OP = 'INSERT' THEN
                IF NEW.status <> 'PROCESSING'
                   OR NEW.result_text IS NOT NULL
                   OR NEW.error_code IS NOT NULL
                   OR NEW.completed_at IS NOT NULL
                   OR NEW.proposals <> '[]'::jsonb
                   OR NEW.tools_used <> '[]'::jsonb THEN
                    RAISE EXCEPTION 'AI runs must begin in PROCESSING state';
                END IF;
                RETURN NEW;
            END IF;
            IF ROW(NEW.id,NEW.tenant_id,NEW.created_by,NEW.provider,NEW.model,
                   NEW.request_hash,NEW.created_at)
               IS DISTINCT FROM
               ROW(OLD.id,OLD.tenant_id,OLD.created_by,OLD.provider,OLD.model,
                   OLD.request_hash,OLD.created_at)
               OR OLD.status <> 'PROCESSING'
               OR NEW.status NOT IN ('COMPLETED','FAILED') THEN
                RAISE EXCEPTION 'AI run identity is immutable and only PROCESSING may finish';
            END IF;
            RETURN NEW;
        END;
        $$
        """
    )

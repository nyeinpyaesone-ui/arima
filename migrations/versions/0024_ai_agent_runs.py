"""Persist tenant-scoped, auditable AI planning runs."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0024_ai_agent_runs"
down_revision = "0023_supplier_advances"
branch_labels = None
depends_on = None


def upgrade():
    op.create_table(
        "ai_agent_runs",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("provider", sa.String(32), nullable=False),
        sa.Column("model", sa.String(120), nullable=False),
        sa.Column("status", sa.String(16), nullable=False),
        sa.Column("request_hash", sa.String(64), nullable=False),
        sa.Column("result_text", sa.Text()),
        sa.Column("proposals", postgresql.JSONB(), nullable=False, server_default=sa.text("'[]'::jsonb")),
        sa.Column("tools_used", postgresql.JSONB(), nullable=False, server_default=sa.text("'[]'::jsonb")),
        sa.Column("error_code", sa.String(48)),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("completed_at", sa.DateTime(timezone=True)),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(
            ["tenant_id", "created_by"],
            ["users.tenant_id", "users.id"],
            ondelete="RESTRICT",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_ai_agent_runs_tenant_id"),
        sa.CheckConstraint(
            "status IN ('PROCESSING','COMPLETED','FAILED')",
            name="ck_ai_agent_runs_status",
        ),
        sa.CheckConstraint(
            "request_hash ~ '^[0-9a-f]{64}$'",
            name="ck_ai_agent_runs_request_hash",
        ),
        sa.CheckConstraint(
            "(status = 'PROCESSING' AND result_text IS NULL AND error_code IS NULL AND completed_at IS NULL) OR "
            "(status = 'COMPLETED' AND result_text IS NOT NULL AND error_code IS NULL AND completed_at IS NOT NULL) OR "
            "(status = 'FAILED' AND result_text IS NULL AND error_code IS NOT NULL AND completed_at IS NOT NULL)",
            name="ck_ai_agent_runs_terminal_state",
        ),
        sa.CheckConstraint(
            "result_text IS NULL OR char_length(result_text) <= 16000",
            name="ck_ai_agent_runs_result_length",
        ),
        sa.CheckConstraint(
            "CASE WHEN jsonb_typeof(proposals) = 'array' THEN jsonb_array_length(proposals) <= 5 ELSE false END",
            name="ck_ai_agent_runs_proposals",
        ),
        sa.CheckConstraint(
            "CASE WHEN jsonb_typeof(tools_used) = 'array' THEN jsonb_array_length(tools_used) <= 1 ELSE false END",
            name="ck_ai_agent_runs_tools_used",
        ),
    )
    op.create_index(
        "ix_ai_agent_runs_tenant_created",
        "ai_agent_runs",
        ["tenant_id", "created_at"],
    )
    op.execute("ALTER TABLE public.ai_agent_runs ENABLE ROW LEVEL SECURITY")
    op.execute("ALTER TABLE public.ai_agent_runs FORCE ROW LEVEL SECURITY")
    op.execute(
        """
        CREATE POLICY tenant_scope_ai_agent_runs ON public.ai_agent_runs
        USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """
    )
    op.execute(
        """
        CREATE FUNCTION public.arima_guard_ai_agent_run()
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
    op.execute(
        """
        CREATE TRIGGER trg_ai_agent_run_guard
        BEFORE INSERT OR UPDATE OR DELETE ON public.ai_agent_runs
        FOR EACH ROW EXECUTE FUNCTION public.arima_guard_ai_agent_run()
        """
    )
    op.execute(
        """
        INSERT INTO permissions (id,code,description) VALUES
          ('90000000-0000-4000-8000-000000000106','ai.agent.use','Run the tenant-scoped AI planning assistant'),
          ('90000000-0000-4000-8000-000000000107','ai.agent.read','Read tenant-scoped AI planning run history')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        "DELETE FROM role_permissions WHERE permission_id IN "
        "(SELECT id FROM permissions WHERE code IN ('ai.agent.use','ai.agent.read'))"
    )
    op.execute("DELETE FROM permissions WHERE code IN ('ai.agent.use','ai.agent.read')")
    op.execute("DROP TRIGGER IF EXISTS trg_ai_agent_run_guard ON public.ai_agent_runs")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_ai_agent_run()")
    op.execute("DROP POLICY IF EXISTS tenant_scope_ai_agent_runs ON public.ai_agent_runs")
    op.drop_index("ix_ai_agent_runs_tenant_created", table_name="ai_agent_runs")
    op.drop_table("ai_agent_runs")

-- Run after every schema migration as the database bootstrap administrator.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\getenv ai_user ARIMA_DB_AI_USER
\getenv ai_read_user ARIMA_DB_AI_READ_USER

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO :"runtime_user";
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO :"runtime_user";

-- Keep migration metadata and append-only / trigger-maintained records protected.
REVOKE ALL ON TABLE alembic_version FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE audit_events FROM :"runtime_user";
REVOKE INSERT, UPDATE, DELETE ON TABLE stock_balances FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE stock_movements FROM :"runtime_user";
REVOKE DELETE ON TABLE idempotency_keys FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE integration_outbox FROM :"runtime_user";
-- Dunning levels may be configured and deactivated by the runtime, never deleted.
REVOKE DELETE ON TABLE dunning_levels FROM :"runtime_user";
-- Dunning actions are append-only collection history.
REVOKE UPDATE, DELETE ON TABLE dunning_actions FROM :"runtime_user";
-- Customer promises are resolved in place, never deleted.
REVOKE DELETE ON TABLE customer_promises FROM :"runtime_user";
-- Budget/encumbrance: runtime reads and creates, approve/lock mediated.
REVOKE UPDATE, DELETE ON TABLE budgets FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE budget_lines FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE encumbrances FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE encumbrance_lines FROM :"runtime_user";
-- AI agent runs: append-only history (trigger guards DELETE; UPDATE is
-- mediated by finalize_run's PROCESSING->terminal transition). Runtime
-- never deletes them.
REVOKE DELETE ON TABLE ai_agent_runs FROM :"runtime_user";
-- AP payment approval rules: created and deactivated, never deleted.
REVOKE DELETE ON TABLE ap_payment_approval_rules FROM :"runtime_user";
-- AP payment approvals: append-only decision history.
REVOKE UPDATE, DELETE ON TABLE ap_payment_approvals FROM :"runtime_user";
-- AP vendor bank-detail changes: verified/rejected in place, never deleted.
REVOKE DELETE ON TABLE ap_vendor_bank_detail_changes FROM :"runtime_user";
-- The permissions catalog is global reference data seeded by migrations; runtime only reads it.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE permissions FROM :"runtime_user";
-- Idempotency evidence of AI runs is immutable history; runtime deletes are operator-only.
-- Idempotency prune audit contains operator invocation details; runtime must not read it.
REVOKE ALL ON TABLE public.idempotency_prune_audit FROM :"runtime_user";
-- Outbox replay audit contains operator invocation details; runtime must not read it.
REVOKE ALL ON TABLE public.outbox_replay_audit FROM :"runtime_user";

-- The worker tenant registry is intentionally private; only its SECURITY DEFINER API may read it.
REVOKE ALL ON TABLE integration_outbox_tenants FROM :"runtime_user";
-- Cycle counts: runtime reads and creates, posting/approval mediated.
REVOKE UPDATE, DELETE ON TABLE inventory_cycle_counts FROM :"runtime_user";
REVOKE UPDATE, DELETE ON TABLE inventory_cycle_count_lines FROM :"runtime_user";

-- AI execution role: read-only, limited to supplier columns used by the
-- allowlisted supplier search tool. Tenant scoping is enforced by forced RLS
-- on suppliers; the AI role may not write to any financial or inventory table.
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM :"ai_user";
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM :"ai_user";
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM :"ai_user";
REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO :"ai_user";
-- Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
GRANT SELECT ON TABLE public.suppliers TO :"ai_user";
REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM :"ai_user";

-- AI read role (arima_ai_read): separate read-only role for tool execution
-- with column-limited SELECT on suppliers only. This role is used by the
-- MCP endpoint and AI tool calls for database-level least privilege.
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM :"ai_read_user";
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM :"ai_read_user";
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM :"ai_read_user";
GRANT USAGE ON SCHEMA public TO :"ai_read_user";
-- Grant table-level SELECT then revoke non-permitted columns (PostgreSQL requires both)
GRANT SELECT ON TABLE public.suppliers TO :"ai_read_user";
REVOKE SELECT (email, tax_identifier, created_at) ON TABLE public.suppliers FROM :"ai_read_user";

-- Verify the grant took effect (table-level SELECT + column restrictions)
DO $$
BEGIN
    IF NOT has_table_privilege(:'ai_read_user', 'public.suppliers', 'SELECT') THEN
        RAISE EXCEPTION 'AI read role % lacks SELECT on public.suppliers after grant', :'ai_read_user';
    END IF;
    -- Verify non-permitted columns are revoked
    IF has_column_privilege(:'ai_read_user', 'public.suppliers', 'email', 'SELECT') THEN
        RAISE EXCEPTION 'AI read role % should not have SELECT on suppliers.email', :'ai_read_user';
    END IF;
    IF has_column_privilege(:'ai_read_user', 'public.suppliers', 'tax_identifier', 'SELECT') THEN
        RAISE EXCEPTION 'AI read role % should not have SELECT on suppliers.tax_identifier', :'ai_read_user';
    END IF;
    IF has_column_privilege(:'ai_read_user', 'public.suppliers', 'created_at', 'SELECT') THEN
        RAISE EXCEPTION 'AI read role % should not have SELECT on suppliers.created_at', :'ai_read_user';
    END IF;
END;
$$;

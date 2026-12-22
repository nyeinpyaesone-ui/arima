-- Run as the disposable bootstrap administrator after migrations and grants.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\getenv migrator_user ARIMA_DB_MIGRATOR_USER
\getenv ai_user ARIMA_DB_AI_USER
\getenv ai_read_user ARIMA_DB_AI_READ_USER

SELECT 1 / CASE WHEN rolsuper = false AND rolbypassrls = false AND rolcanlogin = true AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false THEN 1 ELSE 0 END
FROM pg_roles WHERE rolname = :'runtime_user';

-- Every tenant-owned base table must have both RLS enabled and forced.
-- Catalog-driven coverage prevents new tenant tables from silently escaping
-- this qualification (including supplier advances and AI run history).
-- The outbox tenant registry is global worker metadata, not tenant-owned business
-- data. It is intentionally accessed only by SECURITY DEFINER routines; direct
-- ACLs for PUBLIC, the runtime role, and the worker role are checked separately.
DO $$
DECLARE
    unprotected_table text;
BEGIN
    SELECT c.relname
      INTO unprotected_table
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
      LEFT JOIN pg_attribute a
        ON a.attrelid = c.oid
       AND a.attname = 'tenant_id'
       AND a.attnum > 0
       AND NOT a.attisdropped
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND (a.attname IS NOT NULL OR c.relname = 'tenants')
       AND c.relname <> 'integration_outbox_tenants'
       AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity)
     ORDER BY c.relname
     LIMIT 1;

    IF unprotected_table IS NOT NULL THEN
        RAISE EXCEPTION 'tenant-owned table % must ENABLE and FORCE ROW LEVEL SECURITY', unprotected_table;
    END IF;
END;
$$;

SELECT 1 / CASE WHEN
    has_table_privilege(:'runtime_user','public.stock_balances','SELECT')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_balances','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.audit_events','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.audit_events','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_movements','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.stock_movements','DELETE')
    AND has_table_privilege(:'runtime_user','public.dunning_levels','SELECT')
    AND has_table_privilege(:'runtime_user','public.dunning_levels','INSERT')
    AND has_table_privilege(:'runtime_user','public.dunning_levels','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.dunning_levels','DELETE')
    AND has_table_privilege(:'runtime_user','public.dunning_actions','SELECT')
    AND has_table_privilege(:'runtime_user','public.dunning_actions','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.dunning_actions','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.dunning_actions','DELETE')
    AND has_table_privilege(:'runtime_user','public.customer_promises','SELECT')
    AND has_table_privilege(:'runtime_user','public.customer_promises','INSERT')
    AND has_table_privilege(:'runtime_user','public.customer_promises','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.customer_promises','DELETE')
    -- Budget/encumbrance: runtime reads and creates, approve/lock mediated.
    AND has_table_privilege(:'runtime_user','public.budgets','SELECT')
    AND has_table_privilege(:'runtime_user','public.budgets','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.budgets','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.budgets','DELETE')
    AND has_table_privilege(:'runtime_user','public.budget_lines','SELECT')
    AND has_table_privilege(:'runtime_user','public.budget_lines','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.budget_lines','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.budget_lines','DELETE')
    AND has_table_privilege(:'runtime_user','public.encumbrances','SELECT')
    AND has_table_privilege(:'runtime_user','public.encumbrances','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.encumbrances','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.encumbrances','DELETE')
    AND has_table_privilege(:'runtime_user','public.encumbrance_lines','SELECT')
    AND has_table_privilege(:'runtime_user','public.encumbrance_lines','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.encumbrance_lines','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.encumbrance_lines','DELETE')
    -- AI agent runs are append-only history; runtime never deletes them.
    -- UPDATE is mediated by finalize_run's PROCESSING->terminal transition
    -- through the existing trg_ai_agent_run_guard trigger.
    AND NOT has_table_privilege(:'runtime_user','public.ai_agent_runs','DELETE')
    -- Cycle counts: runtime reads and creates, posting/approval mediated.
    AND has_table_privilege(:'runtime_user','public.inventory_cycle_counts','SELECT')
    AND has_table_privilege(:'runtime_user','public.inventory_cycle_counts','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.inventory_cycle_counts','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.inventory_cycle_counts','DELETE')
    AND has_table_privilege(:'runtime_user','public.inventory_cycle_count_lines','SELECT')
    AND has_table_privilege(:'runtime_user','public.inventory_cycle_count_lines','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.inventory_cycle_count_lines','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.inventory_cycle_count_lines','DELETE')
    -- AP payment controls: approval rules configurable and deactivatable,
    -- approvals append-only history, bank-detail changes decided in place.
    AND has_table_privilege(:'runtime_user','public.ap_payment_approval_rules','SELECT')
    AND has_table_privilege(:'runtime_user','public.ap_payment_approval_rules','INSERT')
    AND has_table_privilege(:'runtime_user','public.ap_payment_approval_rules','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.ap_payment_approval_rules','DELETE')
    AND has_table_privilege(:'runtime_user','public.ap_payment_approvals','SELECT')
    AND has_table_privilege(:'runtime_user','public.ap_payment_approvals','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.ap_payment_approvals','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.ap_payment_approvals','DELETE')
    AND has_table_privilege(:'runtime_user','public.ap_vendor_bank_detail_changes','SELECT')
    AND has_table_privilege(:'runtime_user','public.ap_vendor_bank_detail_changes','INSERT')
    AND has_table_privilege(:'runtime_user','public.ap_vendor_bank_detail_changes','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.ap_vendor_bank_detail_changes','DELETE')
THEN 1 ELSE 0 END;

SELECT 1 / CASE WHEN count(*) = 2 THEN 1 ELSE 0 END
FROM pg_proc
WHERE proname IN ('arima_apply_stock_movement','arima_apply_stock_reservation')
  AND prosecdef
  AND proconfig @> ARRAY['search_path=pg_catalog, pg_temp'];

SELECT 1 / CASE WHEN
    has_function_privilege(:'runtime_user','public.arima_repair_stock_balances(uuid)','EXECUTE')
    AND NOT has_function_privilege('arima_outbox_worker','public.arima_repair_stock_balances(uuid)','EXECUTE')
    AND EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'public.arima_repair_stock_balances(uuid)'::regprocedure
          AND prosecdef
          AND proconfig @> ARRAY['search_path=pg_catalog, pg_temp']
    )
    AND NOT EXISTS (
        SELECT 1
        FROM pg_proc AS p
        CROSS JOIN LATERAL aclexplode(
            COALESCE(p.proacl, acldefault('f', p.proowner))
        ) AS acl
        WHERE p.oid = 'public.arima_repair_stock_balances(uuid)'::regprocedure
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    )
THEN 1 ELSE 0 END;


-- Budget/cycle-count state transitions are mediated by narrowly granted
-- SECURITY DEFINER functions (migration 0034_budget_cycle_mediators).
-- The runtime role holds EXECUTE on the mediators and no direct UPDATE/DELETE
-- on the underlying tables; PUBLIC holds no EXECUTE on any mediator.
SELECT 1 / CASE WHEN count(*) = 6 THEN 1 ELSE 0 END
FROM pg_proc
WHERE proname IN (
    'arima_budget_approve','arima_budget_lock','arima_budget_line_encumber',
    'arima_cycle_count_start','arima_cycle_count_approve','arima_cycle_count_reject'
)
  AND prosecdef
  AND proconfig @> ARRAY['search_path=pg_catalog, pg_temp'];

SELECT 1 / CASE WHEN
    has_function_privilege(:'runtime_user','public.arima_budget_approve(uuid, uuid, uuid)','EXECUTE')
    AND has_function_privilege(:'runtime_user','public.arima_budget_lock(uuid, uuid, uuid)','EXECUTE')
    AND has_function_privilege(:'runtime_user','public.arima_budget_line_encumber(uuid, uuid, numeric)','EXECUTE')
    AND has_function_privilege(:'runtime_user','public.arima_cycle_count_start(uuid, uuid)','EXECUTE')
    AND has_function_privilege(:'runtime_user','public.arima_cycle_count_approve(uuid, uuid, uuid)','EXECUTE')
    AND has_function_privilege(:'runtime_user','public.arima_cycle_count_reject(uuid, uuid)','EXECUTE')
    AND NOT EXISTS (
        SELECT 1
        FROM pg_proc AS p
        CROSS JOIN LATERAL aclexplode(
            COALESCE(p.proacl, acldefault('f', p.proowner))
        ) AS acl
        WHERE p.proname IN (
            'arima_budget_approve','arima_budget_lock','arima_budget_line_encumber',
            'arima_cycle_count_start','arima_cycle_count_approve','arima_cycle_count_reject'
        )
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    )
THEN 1 ELSE 0 END;


-- The outbox worker is a dedicated NOBYPASSRLS principal. It has no direct
-- table access; its only cross-tenant surface is the narrowly granted worker API.
-- Emit each outbox ACL predicate separately so a failed qualification identifies
-- the exact privilege drift instead of reporting only a division-by-zero error.
SELECT
    (SELECT rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
        AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
     FROM pg_roles WHERE rolname = 'arima_outbox_worker') AS worker_role_is_least_privilege,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','SELECT') AS worker_cannot_read_outbox,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','UPDATE') AS worker_cannot_update_outbox,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT') AS worker_cannot_read_tenant_registry,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','INSERT') AS worker_cannot_insert_tenant_registry,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','UPDATE') AS worker_cannot_update_tenant_registry,
    NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','DELETE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','TRUNCATE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','REFERENCES')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','TRIGGER') AS worker_cannot_delete_tenant_registry,
    NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT') AS worker_cannot_read_registry_columns,
    NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','INSERT') AS worker_cannot_insert_registry_columns,
    NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','UPDATE') AS worker_cannot_update_registry_columns,
    NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','REFERENCES') AS worker_cannot_reference_registry_columns,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT') AS runtime_cannot_read_tenant_registry,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','INSERT') AS runtime_cannot_insert_tenant_registry,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','UPDATE') AS runtime_cannot_update_tenant_registry,
    NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','TRUNCATE')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','REFERENCES')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','TRIGGER') AS runtime_cannot_delete_tenant_registry,
    NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT') AS runtime_cannot_read_registry_columns,
    NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','INSERT') AS runtime_cannot_insert_registry_columns,
    NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','UPDATE') AS runtime_cannot_update_registry_columns,
    NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','REFERENCES') AS runtime_cannot_reference_registry_columns,
    NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_class AS registry
        CROSS JOIN LATERAL aclexplode(
            COALESCE(registry.relacl, acldefault('r', registry.relowner))
        ) AS registry_acl
        WHERE registry.oid = 'public.integration_outbox_tenants'::regclass
          AND registry_acl.grantee = 0
          AND registry_acl.privilege_type IN (
              'SELECT', 'INSERT', 'UPDATE', 'DELETE',
              'TRUNCATE', 'REFERENCES', 'TRIGGER'
          )
    ) AS public_cannot_access_tenant_registry,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_tenant_ids()','EXECUTE') AS worker_can_list_tenants,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS worker_can_claim,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE') AS worker_can_ack,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE') AS worker_can_fail,
    has_function_privilege('arima_outbox_worker','public.arima_outbox_metrics()','EXECUTE') AS worker_can_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_tenant_ids()','EXECUTE') AS runtime_cannot_list_tenants,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE') AS runtime_cannot_claim,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE') AS runtime_cannot_ack,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE') AS runtime_cannot_fail,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_metrics()','EXECUTE') AS runtime_cannot_read_metrics,
    NOT has_function_privilege(:'runtime_user','public.arima_prune_idempotency_keys(uuid,interval,integer)','EXECUTE') AS runtime_cannot_prune_idempotency_keys,
    NOT has_function_privilege(:'runtime_user','public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)','EXECUTE') AS runtime_cannot_prune_idempotency_keys_dry_run,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)','EXECUTE') AS runtime_cannot_outbox_dead_letter_dry_run,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)','EXECUTE') AS runtime_cannot_outbox_dead_letter_replay,
    NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)','EXECUTE') AS runtime_cannot_outbox_dead_letter_batch_replay;

SELECT 1 / CASE WHEN
    (SELECT rolsuper = false AND rolbypassrls = false AND rolcanlogin = true
        AND rolcreatedb = false AND rolcreaterole = false AND rolinherit = false
     FROM pg_roles WHERE rolname = 'arima_outbox_worker')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','SELECT')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox','UPDATE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','INSERT')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','UPDATE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','DELETE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','TRUNCATE')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','REFERENCES')
    AND NOT has_table_privilege('arima_outbox_worker','public.integration_outbox_tenants','TRIGGER')
    AND NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','SELECT')
    AND NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','INSERT')
    AND NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','UPDATE')
    AND NOT has_any_column_privilege('arima_outbox_worker','public.integration_outbox_tenants','REFERENCES')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','INSERT')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','TRUNCATE')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','REFERENCES')
    AND NOT has_table_privilege(:'runtime_user','public.integration_outbox_tenants','TRIGGER')
    AND NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','SELECT')
    AND NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','INSERT')
    AND NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.integration_outbox_tenants','REFERENCES')
    AND NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_class AS registry
        CROSS JOIN LATERAL aclexplode(
            COALESCE(registry.relacl, acldefault('r', registry.relowner))
        ) AS registry_acl
        WHERE registry.oid = 'public.integration_outbox_tenants'::regclass
          AND registry_acl.grantee = 0
          AND registry_acl.privilege_type IN (
              'SELECT', 'INSERT', 'UPDATE', 'DELETE',
              'TRUNCATE', 'REFERENCES', 'TRIGGER'
          )
    )
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_tenant_ids()','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND has_function_privilege('arima_outbox_worker','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_tenant_ids()','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_prune_idempotency_keys(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'runtime_user','public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)','EXECUTE')
THEN 1 ELSE 0 END;

-- Idempotency replay evidence is append/update-only for the runtime role; bounded
-- operator pruning is exposed only through the tenant-scoped SECURITY DEFINER function.
-- Use named assertions so CI identifies the exact privilege drift instead of an opaque
-- division-by-zero failure.
SELECT set_config('arima.runtime_user', :'runtime_user', false);

DO $$
DECLARE
    runtime_role text := current_setting('arima.runtime_user');
    prune_function oid;
BEGIN
    IF has_table_privilege(runtime_role, 'public.integration_outbox', 'UPDATE')
       OR has_any_column_privilege(runtime_role, 'public.integration_outbox', 'UPDATE') THEN
        RAISE EXCEPTION 'runtime role % must not UPDATE integration_outbox at table or column level', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.integration_outbox', 'DELETE') THEN
        RAISE EXCEPTION 'runtime role % must not DELETE integration_outbox', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.integration_outbox', 'TRUNCATE') THEN
        RAISE EXCEPTION 'runtime role % must not TRUNCATE integration_outbox', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.integration_outbox', 'REFERENCES')
       OR has_any_column_privilege(runtime_role, 'public.integration_outbox', 'REFERENCES') THEN
        RAISE EXCEPTION 'runtime role % must not have REFERENCES on integration_outbox at table or column level', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.integration_outbox', 'TRIGGER') THEN
        RAISE EXCEPTION 'runtime role % must not have TRIGGER on integration_outbox', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.idempotency_keys', 'DELETE') THEN
        RAISE EXCEPTION 'runtime role % must not DELETE idempotency_keys', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.idempotency_keys', 'TRUNCATE') THEN
        RAISE EXCEPTION 'runtime role % must not TRUNCATE idempotency_keys', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.idempotency_keys', 'REFERENCES')
       OR has_any_column_privilege(runtime_role, 'public.idempotency_keys', 'REFERENCES') THEN
        RAISE EXCEPTION 'runtime role % must not have REFERENCES on idempotency_keys at table or column level', runtime_role;
    END IF;
    IF has_table_privilege(runtime_role, 'public.idempotency_keys', 'TRIGGER') THEN
        RAISE EXCEPTION 'runtime role % must not have TRIGGER on idempotency_keys', runtime_role;
    END IF;
    IF has_function_privilege(runtime_role, 'public.arima_prune_idempotency_keys(uuid,interval,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'runtime role % must not EXECUTE arima_prune_idempotency_keys', runtime_role;
    END IF;
    IF has_function_privilege('arima_outbox_worker', 'public.arima_prune_idempotency_keys(uuid,interval,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'outbox worker must not EXECUTE arima_prune_idempotency_keys';
    END IF;
    IF has_function_privilege(runtime_role, 'public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'runtime role % must not EXECUTE arima_prune_idempotency_keys_dry_run', runtime_role;
    END IF;
    IF has_function_privilege(runtime_role, 'public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'runtime role % must not EXECUTE arima_outbox_dead_letter_dry_run', runtime_role;
    END IF;
    IF has_function_privilege(runtime_role, 'public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'runtime role % must not EXECUTE arima_outbox_dead_letter_replay', runtime_role;
    END IF;
    IF has_function_privilege(runtime_role, 'public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'runtime role % must not EXECUTE arima_outbox_dead_letter_batch_replay', runtime_role;
    END IF;
    IF has_function_privilege('arima_outbox_worker', 'public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'outbox worker must not EXECUTE arima_prune_idempotency_keys_dry_run';
    END IF;
    IF has_function_privilege('arima_outbox_worker', 'public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'outbox worker must not EXECUTE arima_outbox_dead_letter_dry_run';
    END IF;
    IF has_function_privilege('arima_outbox_worker', 'public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'outbox worker must not EXECUTE arima_outbox_dead_letter_replay';
    END IF;
    IF has_function_privilege('arima_outbox_worker', 'public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'outbox worker must not EXECUTE arima_outbox_dead_letter_batch_replay';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_catalog.pg_proc AS p
        CROSS JOIN LATERAL aclexplode(
            COALESCE(p.proacl, acldefault('f', p.proowner))
        ) AS acl
        WHERE p.oid = to_regprocedure('public.arima_prune_idempotency_keys(uuid,interval,integer)')
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    ) THEN
        RAISE EXCEPTION 'PUBLIC must not EXECUTE arima_prune_idempotency_keys';
    END IF;

    SELECT p.oid
      INTO prune_function
      FROM pg_catalog.pg_proc AS p
     WHERE p.oid = to_regprocedure('public.arima_prune_idempotency_keys(uuid,interval,integer)')
       AND p.prosecdef
       AND p.proconfig @> ARRAY['search_path=pg_catalog, public'];

    IF prune_function IS NULL THEN
        RAISE EXCEPTION 'arima_prune_idempotency_keys must exist as SECURITY DEFINER with fixed search_path';
    END IF;
END;
$$;

-- Global permission catalog is read-only to the runtime role; migrations seed it.
-- Check effective table and column privileges, including grants inherited through
-- PUBLIC or role membership, and report the exact privilege that violates the contract.
DO $permissions_acl$
DECLARE
    runtime_role text := current_setting('arima.runtime_user');
    privilege text;
BEGIN
    IF NOT has_table_privilege(runtime_role, 'public.permissions', 'SELECT') THEN
        RAISE EXCEPTION 'runtime role % must retain SELECT on public.permissions', runtime_role;
    END IF;

    FOREACH privilege IN ARRAY ARRAY['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER']
    LOOP
        IF has_table_privilege(runtime_role, 'public.permissions', privilege) THEN
            RAISE EXCEPTION 'runtime role % must not have % on public.permissions', runtime_role, privilege;
        END IF;
    END LOOP;

    FOREACH privilege IN ARRAY ARRAY['INSERT', 'UPDATE', 'REFERENCES']
    LOOP
        IF has_any_column_privilege(runtime_role, 'public.permissions', privilege) THEN
            RAISE EXCEPTION 'runtime role % must not have column-level % on public.permissions', runtime_role, privilege;
        END IF;
    END LOOP;
END;
$permissions_acl$;

-- Alembic ownership must not confer an RLS bypass to the migration principal.
SELECT 1 / CASE WHEN EXISTS (
    SELECT 1 FROM pg_roles
    WHERE rolname = :'migrator_user'
      AND rolsuper = false
      AND rolbypassrls = false
      AND rolcreatedb = false
      AND rolcreaterole = false
      AND rolinherit = false
) THEN 1 ELSE 0 END;

-- Effective role membership and ownership checks close privilege-escalation
SELECT set_config('arima.runtime_user', :'runtime_user', false);
SELECT set_config('arima.ai_user', :'ai_user', false);

-- paths that rol* attribute checks alone cannot detect. MEMBER catches direct
-- and indirect membership; SET explicitly checks whether SET ROLE is possible.

-- Single source of truth for the forbidden ACL surface that both
-- activatable-membership scans below must reject. Every row is one predicate,
-- so a privilege added here is enforced by both scans and the runtime and
-- worker contracts cannot drift apart.
--
-- `surface` scopes a row: '*' is shared by both scans, while 'runtime' and
-- 'worker' carry only the deliberate differences. The worker's own
-- tenant_ids/claim/ack/fail/metrics EXECUTE grants are its normal API and are
-- therefore absent from this list entirely, and the worker may read
-- integration_outbox directly while the runtime may not.
CREATE OR REPLACE FUNCTION pg_temp.arima_forbidden_acl(probe_role text, probe_surface text)
RETURNS text
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
AS $arima_forbidden_acl$
    SELECT format('%s %s on %s', v.kind, v.privilege, v.object)
      FROM (VALUES
            -- Private outbox tenant registry: global worker metadata that no
            -- activatable membership may reach, even without a direct grant.
            ('*', 'table', 'public.integration_outbox_tenants', 'SELECT'),
            ('*', 'table', 'public.integration_outbox_tenants', 'INSERT'),
            ('*', 'table', 'public.integration_outbox_tenants', 'UPDATE'),
            ('*', 'table', 'public.integration_outbox_tenants', 'DELETE'),
            ('*', 'table', 'public.integration_outbox_tenants', 'TRUNCATE'),
            ('*', 'table', 'public.integration_outbox_tenants', 'REFERENCES'),
            ('*', 'table', 'public.integration_outbox_tenants', 'TRIGGER'),
            ('*', 'column', 'public.integration_outbox_tenants', 'SELECT'),
            ('*', 'column', 'public.integration_outbox_tenants', 'INSERT'),
            ('*', 'column', 'public.integration_outbox_tenants', 'UPDATE'),
            ('*', 'column', 'public.integration_outbox_tenants', 'REFERENCES'),
            -- SECURITY DEFINER entry points are a privileged cross-tenant
            -- surface that the runtime role must not reach through a member
            -- role. The worker's own EXECUTE grants on these are its normal
            -- API, so they are scoped to the runtime scan only.
            ('runtime', 'function', 'public.arima_outbox_tenant_ids()', 'EXECUTE'),
            ('runtime', 'function', 'public.arima_outbox_claim(uuid,integer,integer,integer)', 'EXECUTE'),
            ('runtime', 'function', 'public.arima_outbox_ack(uuid,uuid,uuid)', 'EXECUTE'),
            ('runtime', 'function', 'public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)', 'EXECUTE'),
            ('runtime', 'function', 'public.arima_outbox_metrics()', 'EXECUTE'),
            -- Outbox rows are append-only: lease transitions exist only
            -- through the SECURITY DEFINER worker API. The worker keeps its
            -- direct SELECT; neither scan may activate UPDATE/DELETE.
            ('worker', 'table', 'public.integration_outbox', 'SELECT'),
            ('*', 'table', 'public.integration_outbox', 'UPDATE'),
            ('*', 'table', 'public.integration_outbox', 'DELETE'),
            ('*', 'table', 'public.integration_outbox', 'TRUNCATE'),
            ('*', 'table', 'public.integration_outbox', 'REFERENCES'),
            ('*', 'table', 'public.integration_outbox', 'TRIGGER'),
            ('*', 'column', 'public.integration_outbox', 'UPDATE'),
            ('*', 'column', 'public.integration_outbox', 'REFERENCES'),
            -- Operator-only maintenance entry points.
            ('*', 'function', 'public.arima_prune_idempotency_keys(uuid,interval,integer)', 'EXECUTE'),
            ('*', 'function', 'public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)', 'EXECUTE'),
            ('*', 'function', 'public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)', 'EXECUTE'),
            ('*', 'function', 'public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)', 'EXECUTE'),
            ('*', 'function', 'public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)', 'EXECUTE'),
            ('worker', 'function', 'public.arima_repair_stock_balances(uuid)', 'EXECUTE'),
            -- Idempotency evidence is append/update-only; retention deletion
            -- is exposed only through the operator prune function.
            ('*', 'table', 'public.idempotency_keys', 'DELETE'),
            ('*', 'table', 'public.idempotency_keys', 'TRUNCATE'),
            ('*', 'table', 'public.idempotency_keys', 'REFERENCES'),
            ('*', 'table', 'public.idempotency_keys', 'TRIGGER'),
            ('*', 'column', 'public.idempotency_keys', 'REFERENCES'),
            -- The global permission catalog is readable, never mutable.
            ('*', 'table', 'public.permissions', 'INSERT'),
            ('*', 'table', 'public.permissions', 'UPDATE'),
            ('*', 'table', 'public.permissions', 'DELETE'),
            ('*', 'table', 'public.permissions', 'TRUNCATE'),
            ('*', 'table', 'public.permissions', 'REFERENCES'),
            ('*', 'table', 'public.permissions', 'TRIGGER'),
            ('*', 'column', 'public.permissions', 'INSERT'),
            ('*', 'column', 'public.permissions', 'UPDATE'),
            ('*', 'column', 'public.permissions', 'REFERENCES'),
            -- AR collections: levels may only be deactivated, dunning actions
            -- are append-only history and promises are resolved in place.
            ('*', 'table', 'public.dunning_levels', 'DELETE'),
            ('*', 'table', 'public.dunning_levels', 'TRUNCATE'),
            ('*', 'table', 'public.dunning_levels', 'REFERENCES'),
            ('*', 'table', 'public.dunning_levels', 'TRIGGER'),
            ('*', 'column', 'public.dunning_levels', 'REFERENCES'),
            ('*', 'table', 'public.dunning_actions', 'UPDATE'),
            ('*', 'table', 'public.dunning_actions', 'DELETE'),
            ('*', 'table', 'public.dunning_actions', 'TRUNCATE'),
            ('*', 'table', 'public.dunning_actions', 'REFERENCES'),
            ('*', 'table', 'public.dunning_actions', 'TRIGGER'),
            ('*', 'column', 'public.dunning_actions', 'UPDATE'),
            ('*', 'column', 'public.dunning_actions', 'REFERENCES'),
            ('*', 'table', 'public.customer_promises', 'DELETE'),
            ('*', 'table', 'public.customer_promises', 'TRUNCATE'),
            ('*', 'table', 'public.customer_promises', 'REFERENCES'),
            ('*', 'table', 'public.customer_promises', 'TRIGGER'),
            ('*', 'column', 'public.customer_promises', 'REFERENCES'),
            -- Budget/encumbrance: runtime reads and creates, approve/lock mediated.
            ('*', 'table', 'public.budgets', 'UPDATE'),
            ('*', 'table', 'public.budgets', 'DELETE'),
            ('*', 'table', 'public.budgets', 'TRUNCATE'),
            ('*', 'table', 'public.budgets', 'REFERENCES'),
            ('*', 'table', 'public.budgets', 'TRIGGER'),
            ('*', 'column', 'public.budgets', 'UPDATE'),
            ('*', 'table', 'public.budget_lines', 'UPDATE'),
            ('*', 'table', 'public.budget_lines', 'DELETE'),
            ('*', 'table', 'public.budget_lines', 'TRUNCATE'),
            ('*', 'table', 'public.budget_lines', 'REFERENCES'),
            ('*', 'table', 'public.budget_lines', 'TRIGGER'),
            ('*', 'column', 'public.budget_lines', 'UPDATE'),
            ('*', 'table', 'public.encumbrances', 'UPDATE'),
            ('*', 'table', 'public.encumbrances', 'DELETE'),
            ('*', 'table', 'public.encumbrances', 'TRUNCATE'),
            ('*', 'table', 'public.encumbrances', 'REFERENCES'),
            ('*', 'table', 'public.encumbrances', 'TRIGGER'),
            ('*', 'column', 'public.encumbrances', 'UPDATE'),
            ('*', 'table', 'public.encumbrance_lines', 'UPDATE'),
            ('*', 'table', 'public.encumbrance_lines', 'DELETE'),
            ('*', 'table', 'public.encumbrance_lines', 'TRUNCATE'),
            ('*', 'table', 'public.encumbrance_lines', 'REFERENCES'),
            ('*', 'table', 'public.encumbrance_lines', 'TRIGGER'),
            ('*', 'column', 'public.encumbrance_lines', 'UPDATE'),
            -- AI agent runs are append-only history; runtime never deletes them.
            -- UPDATE is mediated by finalize_run via the existing
            -- trg_ai_agent_run_guard trigger (PROCESSING->terminal only).
            ('*', 'table', 'public.ai_agent_runs', 'DELETE'),
            -- Cycle counts: runtime reads and creates, posting/approval mediated.
            ('*', 'table', 'public.inventory_cycle_counts', 'UPDATE'),
            ('*', 'table', 'public.inventory_cycle_counts', 'DELETE'),
            ('*', 'table', 'public.inventory_cycle_counts', 'TRUNCATE'),
            ('*', 'table', 'public.inventory_cycle_counts', 'REFERENCES'),
            ('*', 'table', 'public.inventory_cycle_counts', 'TRIGGER'),
            ('*', 'column', 'public.inventory_cycle_counts', 'UPDATE'),
            ('*', 'table', 'public.inventory_cycle_count_lines', 'UPDATE'),
            ('*', 'table', 'public.inventory_cycle_count_lines', 'DELETE'),
            ('*', 'table', 'public.inventory_cycle_count_lines', 'TRUNCATE'),
            ('*', 'table', 'public.inventory_cycle_count_lines', 'REFERENCES'),
            ('*', 'table', 'public.inventory_cycle_count_lines', 'TRIGGER'),
            ('*', 'column', 'public.inventory_cycle_count_lines', 'UPDATE'),
            -- AP payment controls: rules never deleted, approvals append-only,
            -- bank-detail changes never deleted.
            ('*', 'table', 'public.ap_payment_approval_rules', 'DELETE'),
            ('*', 'table', 'public.ap_payment_approval_rules', 'TRUNCATE'),
            ('*', 'table', 'public.ap_payment_approval_rules', 'REFERENCES'),
            ('*', 'table', 'public.ap_payment_approval_rules', 'TRIGGER'),
            ('*', 'column', 'public.ap_payment_approval_rules', 'REFERENCES'),
            ('*', 'table', 'public.ap_payment_approvals', 'UPDATE'),
            ('*', 'table', 'public.ap_payment_approvals', 'DELETE'),
            ('*', 'table', 'public.ap_payment_approvals', 'TRUNCATE'),
            ('*', 'table', 'public.ap_payment_approvals', 'REFERENCES'),
            ('*', 'table', 'public.ap_payment_approvals', 'TRIGGER'),
            ('*', 'column', 'public.ap_payment_approvals', 'UPDATE'),
            ('*', 'column', 'public.ap_payment_approvals', 'REFERENCES'),
            ('*', 'table', 'public.ap_vendor_bank_detail_changes', 'DELETE'),
            ('*', 'table', 'public.ap_vendor_bank_detail_changes', 'TRUNCATE'),
            ('*', 'table', 'public.ap_vendor_bank_detail_changes', 'REFERENCES'),
            ('*', 'table', 'public.ap_vendor_bank_detail_changes', 'TRIGGER'),
            ('*', 'column', 'public.ap_vendor_bank_detail_changes', 'REFERENCES')
      ) AS v(surface, kind, object, privilege)
     WHERE (v.surface = '*' OR v.surface = probe_surface)
       AND (
           CASE v.kind
               WHEN 'table' THEN has_table_privilege(probe_role, v.object, v.privilege)
               WHEN 'column' THEN has_any_column_privilege(probe_role, v.object, v.privilege)
               WHEN 'function' THEN has_function_privilege(probe_role, v.object, v.privilege)
               -- Fail closed on a mistyped check kind: every scan reports the
               -- offending row instead of silently skipping an unenforced
               -- privilege.
               ELSE TRUE
           END
       )
     LIMIT 1;
$arima_forbidden_acl$;

DO $$
DECLARE
    runtime_oid oid;
    worker_oid oid;
    ai_oid oid;
    privileged_role text;
    privileged_acl text;
    worker_privileged_role text;
    worker_privileged_acl text;
    ai_privileged_role text;
    ai_privileged_acl text;
    owned_object text;
BEGIN
    SELECT oid INTO runtime_oid
      FROM pg_catalog.pg_roles
     WHERE rolname = current_setting('arima.runtime_user');

    IF runtime_oid IS NULL THEN
        RAISE EXCEPTION 'runtime role % does not exist', current_setting('arima.runtime_user');
    END IF;

    SELECT r.rolname,
           pg_temp.arima_forbidden_acl(r.rolname, 'runtime')
      INTO privileged_role, privileged_acl
      FROM pg_catalog.pg_roles r
     WHERE r.oid <> runtime_oid
       AND (
           r.rolsuper
           OR r.rolbypassrls
           OR r.rolcreaterole
           OR r.rolcreatedb
           OR r.rolname IN (
               'pg_read_all_data',
               'pg_write_all_data',
               'pg_read_server_files',
               'pg_write_server_files',
               'pg_execute_server_program',
               'pg_signal_backend'
           )
           OR r.rolname = 'arima_outbox_worker'
           -- The forbidden runtime ACL surface is declared once in
           -- pg_temp.arima_forbidden_acl(); a non-NULL result means the
           -- candidate role exposes a privilege no activatable membership may
           -- hold, so it is OR-ed into this predicate group exactly as the
           -- inline list was.
           OR pg_temp.arima_forbidden_acl(r.rolname, 'runtime') IS NOT NULL
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_class c
               WHERE c.relowner = r.oid
                 AND c.relnamespace IN (
                     SELECT n.oid FROM pg_catalog.pg_namespace n
                     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
                 )
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_namespace n
               WHERE n.nspowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_proc p
               JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
               WHERE p.proowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
       )
       AND (
           pg_catalog.pg_has_role(runtime_oid, r.oid, 'MEMBER')
           OR pg_catalog.pg_has_role(runtime_oid, r.oid, 'SET')
       )
     ORDER BY r.rolname
     LIMIT 1;

    IF privileged_role IS NOT NULL THEN
        RAISE EXCEPTION
            'runtime role % has effective membership in privileged role % (forbidden ACL: %)',
            current_setting('arima.runtime_user'), privileged_role,
            COALESCE(privileged_acl, 'n/a (matched a privileged role attribute)');
    END IF;

    SELECT oid INTO worker_oid
      FROM pg_catalog.pg_roles
     WHERE rolname = 'arima_outbox_worker';

    IF worker_oid IS NULL THEN
        RAISE EXCEPTION 'outbox worker role % does not exist', 'arima_outbox_worker';
    END IF;

    SELECT r.rolname,
           pg_temp.arima_forbidden_acl(r.rolname, 'worker')
      INTO worker_privileged_role, worker_privileged_acl
      FROM pg_catalog.pg_roles r
     WHERE r.oid <> worker_oid
       AND (
           r.rolsuper
           OR r.rolbypassrls
           OR r.rolcreaterole
           OR r.rolcreatedb
           OR r.rolname IN (
               'pg_read_all_data',
               'pg_write_all_data',
               'pg_read_server_files',
               'pg_write_server_files',
               'pg_execute_server_program',
               'pg_signal_backend'
           )
           OR r.rolname = current_setting('arima.runtime_user')
           -- The effective-privilege predicates above cannot see a NOINHERIT
           -- membership the worker could activate with SET ROLE, so the
           -- forbidden worker ACL surface is declared once in
           -- pg_temp.arima_forbidden_acl() with surface 'worker' and is
           -- OR-ed into this predicate group exactly as the inline list was.
           -- The worker's own tenant_ids/claim/ack/fail/metrics EXECUTE grants
           -- are its normal API and are deliberately absent from that list, as
           -- is its direct integration_outbox SELECT.
           OR pg_temp.arima_forbidden_acl(r.rolname, 'worker') IS NOT NULL
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_class c
               WHERE c.relowner = r.oid
                 AND c.relnamespace IN (
                     SELECT n.oid FROM pg_catalog.pg_namespace n
                     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
                 )
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_namespace n
               WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
                 AND n.nspowner = r.oid
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_proc p
               JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
               WHERE p.proowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
       )
       AND (
           pg_catalog.pg_has_role(worker_oid, r.oid, 'MEMBER')
           OR pg_catalog.pg_has_role(worker_oid, r.oid, 'SET')
       )
     ORDER BY r.rolname
     LIMIT 1;

    IF worker_privileged_role IS NOT NULL THEN
        RAISE EXCEPTION
            'outbox worker role % has effective membership in privileged role % (forbidden ACL: %)',
            'arima_outbox_worker', worker_privileged_role,
            COALESCE(worker_privileged_acl, 'n/a (matched a privileged role attribute)');
    END IF;

    -- AI execution role must not be able to activate membership in any
    -- privileged role (e.g. arima_runtime) via SET ROLE, which would bypass
    -- its table-level revokes and grant blanket DML on financial/inventory/
    -- audit/outbox tables.
    SELECT oid INTO ai_oid
      FROM pg_catalog.pg_roles
     WHERE rolname = current_setting('arima.ai_user');

    IF ai_oid IS NULL THEN
        RAISE EXCEPTION 'AI role % does not exist', current_setting('arima.ai_user');
    END IF;

    SELECT r.rolname,
           pg_temp.arima_forbidden_acl(r.rolname, 'ai_read')
      INTO ai_privileged_role, ai_privileged_acl
      FROM pg_catalog.pg_roles r
     WHERE r.oid <> ai_oid
       AND (
           r.rolsuper
           OR r.rolbypassrls
           OR r.rolcreaterole
           OR r.rolcreatedb
           OR r.rolname IN (
               'pg_read_all_data',
               'pg_write_all_data',
               'pg_read_server_files',
               'pg_write_server_files',
               'pg_execute_server_program',
               'pg_signal_backend'
           )
           OR r.rolname = current_setting('arima.runtime_user')
           OR r.rolname = 'arima_outbox_worker'
           OR pg_temp.arima_forbidden_acl(r.rolname, 'ai_read') IS NOT NULL
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_class c
               WHERE c.relowner = r.oid
                 AND c.relnamespace IN (
                     SELECT n.oid FROM pg_catalog.pg_namespace n
                     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
                 )
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_namespace n
               WHERE n.nspowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_proc p
               JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
               WHERE p.proowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
       )
       AND (
           pg_catalog.pg_has_role(ai_oid, r.oid, 'MEMBER')
           OR pg_catalog.pg_has_role(ai_oid, r.oid, 'SET')
       )
     ORDER BY r.rolname
     LIMIT 1;

    IF ai_privileged_role IS NOT NULL THEN
        RAISE EXCEPTION
            'AI role % has effective membership in privileged role % (forbidden ACL: %)',
            current_setting('arima.ai_user'), ai_privileged_role,
            COALESCE(ai_privileged_acl, 'n/a (matched a privileged role attribute)');
    END IF;

    -- AI read role membership scan (mirrors AI role scan)
    SELECT oid INTO ai_oid
      FROM pg_catalog.pg_roles
     WHERE rolname = current_setting('arima.ai_read_user');

    IF ai_oid IS NULL THEN
        RAISE EXCEPTION 'AI read role % does not exist', current_setting('arima.ai_read_user');
    END IF;

    SELECT r.rolname,
           pg_temp.arima_forbidden_acl(r.rolname, 'ai_read')
      INTO ai_privileged_role, ai_privileged_acl
      FROM pg_catalog.pg_roles r
     WHERE r.oid <> ai_oid
       AND (
           r.rolsuper
           OR r.rolbypassrls
           OR r.rolcreaterole
           OR r.rolcreatedb
           OR r.rolname IN (
               'pg_read_all_data',
               'pg_write_all_data',
               'pg_read_server_files',
               'pg_write_server_files',
               'pg_execute_server_program',
               'pg_signal_backend'
           )
           OR r.rolname = current_setting('arima.runtime_user')
           OR r.rolname = 'arima_outbox_worker'
           OR pg_temp.arima_forbidden_acl(r.rolname, 'ai_read') IS NOT NULL
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_class c
               WHERE c.relowner = r.oid
                 AND c.relnamespace IN (
                     SELECT n.oid FROM pg_catalog.pg_namespace n
                     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
                 )
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_namespace n
               WHERE n.nspowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
           OR EXISTS (
               SELECT 1 FROM pg_catalog.pg_proc p
               JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
               WHERE p.proowner = r.oid
                 AND n.nspname NOT IN ('pg_catalog', 'information_schema')
           )
       )
       AND (
           pg_catalog.pg_has_role(ai_oid, r.oid, 'MEMBER')
           OR pg_catalog.pg_has_role(ai_oid, r.oid, 'SET')
       )
     ORDER BY r.rolname
     LIMIT 1;

    IF ai_privileged_role IS NOT NULL THEN
        RAISE EXCEPTION
            'AI read role % has effective membership in privileged role % (forbidden ACL: %)',
            current_setting('arima.ai_read_user'), ai_privileged_role,
            COALESCE(ai_privileged_acl, 'n/a (matched a privileged role attribute)');
    END IF;

    SELECT format('%I.%I', n.nspname, c.relname)
      INTO owned_object
      FROM pg_catalog.pg_class c
      JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
       AND c.relowner = runtime_oid
     ORDER BY n.nspname, c.relname
     LIMIT 1;

    IF owned_object IS NOT NULL THEN
        RAISE EXCEPTION 'runtime role % owns protected relation %',
            current_setting('arima.runtime_user'), owned_object;
    END IF;

    SELECT format('schema %I', n.nspname)
      INTO owned_object
      FROM pg_catalog.pg_namespace n
     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
       AND n.nspowner = runtime_oid
     ORDER BY n.nspname
     LIMIT 1;

    IF owned_object IS NOT NULL THEN
        RAISE EXCEPTION 'runtime role % owns %', current_setting('arima.runtime_user'), owned_object;
    END IF;

    SELECT format('%I.%I', n.nspname, p.proname)
      INTO owned_object
      FROM pg_catalog.pg_proc p
      JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
       AND p.proowner = runtime_oid
     ORDER BY n.nspname, p.proname
     LIMIT 1;

    IF owned_object IS NOT NULL THEN
        RAISE EXCEPTION 'runtime role % owns routine %',
            current_setting('arima.runtime_user'), owned_object;
    END IF;
END;
$$;

-- Table-level REVOKE does not cancel separately granted column privileges.
-- Reject column-level write grants on append-only or derived inventory tables.
SELECT 1 / CASE WHEN
    NOT has_any_column_privilege(:'runtime_user','public.audit_events','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.stock_movements','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.stock_balances','INSERT')
    AND NOT has_any_column_privilege(:'runtime_user','public.stock_balances','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.dunning_actions','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.dunning_actions','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.dunning_levels','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.customer_promises','DELETE')
    AND NOT has_any_column_privilege(:'runtime_user','public.budgets','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.budget_lines','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.encumbrances','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.encumbrance_lines','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.inventory_cycle_counts','UPDATE')
    AND NOT has_any_column_privilege(:'runtime_user','public.inventory_cycle_count_lines','UPDATE')
    -- AP payment controls: rules and bank-detail changes never deleted;
    -- approvals append-only (no column UPDATE, no table DELETE).
    AND NOT has_table_privilege(:'runtime_user','public.ap_payment_approval_rules','DELETE')
    AND NOT has_any_column_privilege(:'runtime_user','public.ap_payment_approvals','UPDATE')
    AND NOT has_table_privilege(:'runtime_user','public.ap_payment_approvals','DELETE')
    AND NOT has_table_privilege(:'runtime_user','public.ap_vendor_bank_detail_changes','DELETE')
THEN 1 ELSE 0 END;

-- AI execution role must be read-only and restricted: least privilege on
-- suppliers only, no write access to any financial, inventory, audit, or
-- outbox table, no schema ownership, no role attributes that permit escalation.
SELECT 1 / CASE WHEN
    EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = :'ai_user'
          AND rolsuper = false
          AND rolbypassrls = false
          AND rolcanlogin = true
          AND rolcreatedb = false
          AND rolcreaterole = false
          AND rolinherit = false
    )
    AND has_any_column_privilege(:'ai_user','public.suppliers','SELECT')
    AND NOT has_any_column_privilege(:'ai_user','public.suppliers','INSERT')
    AND NOT has_any_column_privilege(:'ai_user','public.suppliers','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.journal_entries','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.journal_entries','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.journal_entries','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.journal_entries','DELETE')
    AND NOT has_table_privilege(:'ai_user','public.stock_movements','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.stock_movements','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.stock_movements','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.stock_movements','DELETE')
    AND NOT has_table_privilege(:'ai_user','public.stock_balances','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.stock_balances','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.stock_balances','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.stock_balances','DELETE')
    AND NOT has_table_privilege(:'ai_user','public.audit_events','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.audit_events','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.audit_events','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.audit_events','DELETE')
    AND NOT has_table_privilege(:'ai_user','public.integration_outbox','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.integration_outbox','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.integration_outbox','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.integration_outbox','DELETE')
    AND NOT has_table_privilege(:'ai_user','public.ai_agent_runs','SELECT')
    AND NOT has_table_privilege(:'ai_user','public.ai_agent_runs','INSERT')
    AND NOT has_table_privilege(:'ai_user','public.ai_agent_runs','UPDATE')
    AND NOT has_table_privilege(:'ai_user','public.ai_agent_runs','DELETE')
    AND NOT has_function_privilege(:'ai_user','public.arima_prune_idempotency_keys(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'ai_user','public.arima_outbox_tenant_ids()','EXECUTE')
THEN 1 ELSE 0 END;

-- AI read role (arima_ai_read) must be read-only and restricted: least privilege on
-- suppliers only (column-limited), no write access to any financial, inventory, audit, or
-- outbox table, no schema ownership, no role attributes that permit escalation.
SELECT 1 / CASE WHEN
    EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = :'ai_read_user'
          AND rolsuper = false
          AND rolbypassrls = false
          AND rolcanlogin = true
          AND rolcreatedb = false
          AND rolcreaterole = false
          AND rolinherit = false
    )
    AND has_any_column_privilege(:'ai_read_user','public.suppliers','SELECT')
    AND NOT has_any_column_privilege(:'ai_read_user','public.suppliers','INSERT')
    AND NOT has_any_column_privilege(:'ai_read_user','public.suppliers','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.journal_entries','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.journal_entries','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.journal_entries','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.journal_entries','DELETE')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_movements','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_movements','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_movements','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_movements','DELETE')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_balances','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_balances','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_balances','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.stock_balances','DELETE')
    AND NOT has_table_privilege(:'ai_read_user','public.audit_events','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.audit_events','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.audit_events','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.audit_events','DELETE')
    AND NOT has_table_privilege(:'ai_read_user','public.integration_outbox','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.integration_outbox','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.integration_outbox','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.integration_outbox','DELETE')
    AND NOT has_table_privilege(:'ai_read_user','public.ai_agent_runs','SELECT')
    AND NOT has_table_privilege(:'ai_read_user','public.ai_agent_runs','INSERT')
    AND NOT has_table_privilege(:'ai_read_user','public.ai_agent_runs','UPDATE')
    AND NOT has_table_privilege(:'ai_read_user','public.ai_agent_runs','DELETE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_prune_idempotency_keys(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_prune_idempotency_keys_dry_run(uuid,interval,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_dead_letter_dry_run(uuid,integer,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_dead_letter_replay(uuid,uuid,uuid,text,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_dead_letter_batch_replay(uuid,integer,uuid,text,boolean)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_claim(uuid,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_ack(uuid,uuid,uuid)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer)','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_metrics()','EXECUTE')
    AND NOT has_function_privilege(:'ai_read_user','public.arima_outbox_tenant_ids()','EXECUTE')
THEN 1 ELSE 0 END;

-- Catch-all: arima_ai must hold no table-level privileges on any table
-- except public.suppliers (column-SELECT on four named columns only). This
-- prevents a future table added without a corresponding REVOKE ALL from
-- silently leaking access to the AI role.
DO $$
DECLARE
    leaked_table text;
BEGIN
    SELECT c.relname
      INTO leaked_table
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND c.relname <> 'suppliers'
       AND (
           has_table_privilege(current_setting('arima.ai_user'), c.oid, 'SELECT')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'INSERT')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'UPDATE')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'DELETE')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'TRUNCATE')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'REFERENCES')
           OR has_table_privilege(current_setting('arima.ai_user'), c.oid, 'TRIGGER')
       )
     ORDER BY c.relname
     LIMIT 1;

    IF leaked_table IS NOT NULL THEN
        RAISE EXCEPTION 'AI role % has unexpected table privilege on %', current_setting('arima.ai_user'), leaked_table;
    END IF;
END;
$$;

-- Catch-all: arima_ai_read must hold no table-level privileges on any table
-- except public.suppliers (column-SELECT on four named columns only). This
-- prevents a future table added without a corresponding REVOKE ALL from
-- silently leaking access to the AI read role.
DO $$
DECLARE
    leaked_table text;
BEGIN
    SELECT c.relname
      INTO leaked_table
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname = 'public'
       AND c.relkind IN ('r', 'p')
       AND c.relname <> 'suppliers'
       AND (
           has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'SELECT')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'INSERT')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'UPDATE')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'DELETE')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'TRUNCATE')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'REFERENCES')
           OR has_table_privilege(current_setting('arima.ai_read_user'), c.oid, 'TRIGGER')
       )
     ORDER BY c.relname
     LIMIT 1;

    IF leaked_table IS NOT NULL THEN
        RAISE EXCEPTION 'AI read role % has unexpected table privilege on %', current_setting('arima.ai_read_user'), leaked_table;
    END IF;
END;
$$;

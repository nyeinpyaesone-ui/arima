-- Test-only stand-in for the Supabase-managed RLS event trigger.
-- The hosted project owns this object; never deploy this fixture remotely.
CREATE OR REPLACE FUNCTION public.rls_auto_enable()
RETURNS event_trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog
AS $function$
DECLARE
    v_command record;
BEGIN
    FOR v_command IN
        SELECT * FROM pg_event_trigger_ddl_commands()
    LOOP
        IF v_command.schema_name = 'public'
           AND v_command.object_type = 'table'
           AND v_command.command_tag IN ('CREATE TABLE', 'CREATE TABLE AS', 'SELECT INTO')
        THEN
            EXECUTE format(
                'ALTER TABLE %s ENABLE ROW LEVEL SECURITY',
                v_command.object_identity
            );
        END IF;
    END LOOP;
END;
$function$;

ALTER FUNCTION public.rls_auto_enable() OWNER TO postgres;

CREATE EVENT TRIGGER ensure_rls
    ON ddl_command_end
    EXECUTE FUNCTION public.rls_auto_enable();

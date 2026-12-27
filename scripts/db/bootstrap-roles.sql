-- Local development only. Run as the disposable PostgreSQL bootstrap administrator.
\getenv runtime_user ARIMA_DB_RUNTIME_USER
\getenv runtime_password ARIMA_DB_RUNTIME_PASSWORD
\getenv migrator_user ARIMA_DB_MIGRATOR_USER
\getenv migrator_password ARIMA_DB_MIGRATOR_PASSWORD
\getenv outbox_password ARIMA_DB_OUTBOX_PASSWORD
\getenv ai_user ARIMA_DB_AI_USER
\getenv ai_password ARIMA_DB_AI_PASSWORD
\getenv database_name POSTGRES_DB

SELECT format(
    'CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD %L',
    :'runtime_user',
    :'runtime_password'
)
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'runtime_user')
\gexec

SELECT format(
    'CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD %L',
    :'migrator_user',
    :'migrator_password'
)
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'migrator_user')
\gexec

ALTER ROLE :"runtime_user"
    WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS
    PASSWORD :'runtime_password';

SELECT format(
    'CREATE ROLE arima_outbox_worker LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD %L',
    :'outbox_password'
)
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'arima_outbox_worker')
\gexec

ALTER ROLE arima_outbox_worker
    WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS
    PASSWORD :'outbox_password';

ALTER ROLE :"migrator_user"
    WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS
    PASSWORD :'migrator_password';

-- Fail closed: never provision the AI role with an empty password. dev-env-setup.sh
-- rejects an empty ARIMA_DB_AI_PASSWORD before running this script; this guard also
-- covers direct psql invocations. Only a boolean flag enters the GUC, never the secret,
-- and it is read via current_setting() (psql vars must not be interpolated in a DO block).
SELECT set_config('arima.ai_password_set', CASE WHEN :'ai_password' = '' THEN 'false' ELSE 'true' END, false);

DO $$
DECLARE
    ai_password_set text := current_setting('arima.ai_password_set');
BEGIN
    IF ai_password_set <> 'true' THEN
        RAISE EXCEPTION 'ARIMA_DB_AI_PASSWORD is empty; refusing to provision the AI role with an empty password';
    END IF;
END
$$;

SELECT format(
    'CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD %L',
    :'ai_user',
    :'ai_password'
)
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'ai_user')
\gexec

ALTER ROLE :"ai_user"
    WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS
    PASSWORD :'ai_password';

GRANT CONNECT ON DATABASE :"database_name" TO :"runtime_user", :"migrator_user", arima_outbox_worker, :"ai_user";
GRANT USAGE ON SCHEMA public TO :"runtime_user", arima_outbox_worker, :"ai_user";
GRANT USAGE, CREATE ON SCHEMA public TO :"migrator_user";

-- Default grants apply only to objects created by the migration owner.
ALTER DEFAULT PRIVILEGES FOR ROLE :"migrator_user" IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO :"runtime_user";
ALTER DEFAULT PRIVILEGES FOR ROLE :"migrator_user" IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO :"runtime_user";

-- Test-only outbox worker role required by the Alembic outbox migration.
CREATE ROLE arima_outbox_worker NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;

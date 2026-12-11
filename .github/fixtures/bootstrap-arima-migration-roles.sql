-- Test-only runtime role required by the Alembic outbox migration.
CREATE ROLE arima_runtime NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;

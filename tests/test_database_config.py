from app.database import normalize_async_database_url, normalize_database_url


def test_legacy_postgres_url_normalizes_for_sync_driver():
    assert normalize_database_url("postgres://u:p@h/db") == "postgresql+psycopg://u:p@h/db"


def test_postgresql_url_normalizes_for_sync_driver():
    assert normalize_database_url("postgresql://u:p@h/db") == "postgresql+psycopg://u:p@h/db"


def test_legacy_postgres_url_normalizes_for_async_driver():
    assert normalize_async_database_url("postgres://u:p@h/db") == "postgresql+asyncpg://u:p@h/db"


def test_psycopg_url_normalizes_for_async_driver():
    assert (
        normalize_async_database_url("postgresql+psycopg://u:p@h/db")
        == "postgresql+asyncpg://u:p@h/db"
    )

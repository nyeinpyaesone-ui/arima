from app.database import normalize_database_url


def test_legacy_postgres_url_normalizes():
    assert normalize_database_url("postgres://u:p@h/db") == "postgresql+psycopg://u:p@h/db"

def test_postgresql_url_normalizes():
    assert normalize_database_url("postgresql://u:p@h/db") == "postgresql+psycopg://u:p@h/db"

import os
from collections.abc import Iterator

import pytest
from fastapi.testclient import TestClient
from sqlalchemy import create_engine
from sqlalchemy.engine import Engine

from app.database import normalize_database_url
from app.main import app


@pytest.fixture(scope="session")
def client():
    with TestClient(app) as test_client:
        yield test_client


def _require_database_url(variable: str, message: str) -> str:
    database_url = os.getenv(variable)
    if database_url:
        return database_url
    if os.getenv("ARIMA_REQUIRE_DB_TESTS") == "1":
        pytest.fail(f"{message} (ARIMA_REQUIRE_DB_TESTS=1 forbids skipping database tests)")
    pytest.skip(message)


def pytest_configure(config: pytest.Config) -> None:
    if os.getenv("ARIMA_REQUIRE_DB_TESTS") != "1":
        return
    missing = [
        variable
        for variable in ("DATABASE_URL", "RUST_DATABASE_URL")
        if not os.getenv(variable)
    ]
    if missing:
        raise pytest.UsageError(
            "ARIMA_REQUIRE_DB_TESTS=1 requires database environment variables: "
            + ", ".join(missing)
        )


@pytest.fixture(scope="session")
def sync_engine() -> Iterator[Engine]:
    database_url = _require_database_url(
        "DATABASE_URL", "DATABASE_URL is not configured for PostgreSQL integration tests"
    )
    engine = create_engine(normalize_database_url(database_url), pool_pre_ping=True)
    try:
        yield engine
    finally:
        engine.dispose()


@pytest.fixture(scope="session")
def runtime_engine() -> Iterator[Engine]:
    database_url = _require_database_url(
        "RUST_DATABASE_URL", "RUST_DATABASE_URL is required for runtime-role integration tests"
    )
    engine = create_engine(normalize_database_url(database_url), pool_pre_ping=True)
    try:
        yield engine
    finally:
        engine.dispose()

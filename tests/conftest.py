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


@pytest.fixture(scope="session")
def sync_engine() -> Iterator[Engine]:
    database_url = os.getenv("DATABASE_URL")
    if not database_url:
        pytest.skip("DATABASE_URL is not configured for PostgreSQL integration tests")

    engine = create_engine(normalize_database_url(database_url), pool_pre_ping=True)
    try:
        yield engine
    finally:
        engine.dispose()

@pytest.fixture(scope="session")
def runtime_engine() -> Iterator[Engine]:
    database_url = os.getenv("RUST_DATABASE_URL")
    if not database_url:
        pytest.skip("RUST_DATABASE_URL is required for runtime-role integration tests")
    engine = create_engine(normalize_database_url(database_url), pool_pre_ping=True)
    try:
        yield engine
    finally:
        engine.dispose()

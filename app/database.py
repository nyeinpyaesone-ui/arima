"""Async application database and synchronous migration/test connections."""

import os

from sqlalchemy import create_engine, text
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.orm import sessionmaker


def normalize_database_url(value: str) -> str:
    """Normalize a database URL for synchronous Alembic and integration tests."""
    if value.startswith("postgres://"):
        return value.replace("postgres://", "postgresql+psycopg://", 1)
    if value.startswith("postgresql://"):
        return value.replace("postgresql://", "postgresql+psycopg://", 1)
    if value.startswith("postgresql+asyncpg://"):
        return value.replace("postgresql+asyncpg://", "postgresql+psycopg://", 1)
    return value


def normalize_async_database_url(value: str) -> str:
    """Normalize a database URL for the asynchronous FastAPI runtime."""
    if value.startswith("postgres://"):
        return value.replace("postgres://", "postgresql+asyncpg://", 1)
    if value.startswith("postgresql://"):
        return value.replace("postgresql://", "postgresql+asyncpg://", 1)
    if value.startswith("postgresql+psycopg://"):
        return value.replace("postgresql+psycopg://", "postgresql+asyncpg://", 1)
    return value


def get_database_url() -> str | None:
    return os.getenv("DATABASE_URL")


DATABASE_URL = get_database_url()
ASYNC_DATABASE_URL = normalize_async_database_url(DATABASE_URL) if DATABASE_URL else None
SYNC_DATABASE_URL = normalize_database_url(DATABASE_URL) if DATABASE_URL else None

# FastAPI request handling uses the async engine/session factory.
engine = (
    create_async_engine(ASYNC_DATABASE_URL, pool_pre_ping=True, pool_recycle=300)
    if ASYNC_DATABASE_URL
    else None
)
AsyncSessionLocal = (
    async_sessionmaker(engine, class_=AsyncSession, autoflush=False, expire_on_commit=False)
    if engine
    else None
)

# Alembic and PostgreSQL security integration tests use a separate sync driver.
sync_engine = (
    create_engine(SYNC_DATABASE_URL, pool_pre_ping=True, pool_recycle=300)
    if SYNC_DATABASE_URL
    else None
)
SessionLocal = (
    sessionmaker(bind=sync_engine, autoflush=False, expire_on_commit=False)
    if sync_engine
    else None
)


async def check_database() -> bool:
    if engine is None:
        return False
    async with engine.connect() as connection:
        await connection.execute(text("SELECT 1"))
    return True

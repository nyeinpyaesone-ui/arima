"""Async application database connection for FastAPI."""

import os

from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine


def normalize_database_url(value: str) -> str:
    """Normalize a database URL for synchronous Alembic and test connections."""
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


async def check_database() -> bool:
    if engine is None:
        return False
    async with engine.connect() as connection:
        await connection.execute(text("SELECT 1"))
    return True

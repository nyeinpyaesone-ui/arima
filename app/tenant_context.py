"""Transaction-local tenant context for PostgreSQL row-level security."""

from uuid import UUID

from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import Session


def set_tenant_context(session: Session, tenant_id: UUID | str) -> None:
    """Set tenant context for synchronous migrations/integration tests."""
    session.execute(
        text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
        {"tenant_id": str(tenant_id)},
    )


async def set_tenant_context_async(session: AsyncSession, tenant_id: UUID | str) -> None:
    """Set the authenticated tenant for the current async request transaction."""
    await session.execute(
        text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
        {"tenant_id": str(tenant_id)},
    )

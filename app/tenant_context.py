"""Transaction-local tenant context for PostgreSQL row-level security."""

from uuid import UUID

from sqlalchemy import text
from sqlalchemy.orm import Session


def set_tenant_context(session: Session, tenant_id: UUID | str) -> None:
    """Bind the authenticated tenant to the current transaction.

    The third set_config argument makes the setting transaction-local so pooled
    connections cannot leak one request's tenant context into another request.
    Call this after opening the transaction and before any tenant-scoped query.
    """
    session.execute(
        text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
        {"tenant_id": str(tenant_id)},
    )

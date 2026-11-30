"""FastAPI authentication and permission dependencies."""

from dataclasses import dataclass
from typing import Annotated
from uuid import UUID

from fastapi import Depends, HTTPException
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from sqlalchemy import and_, select
from sqlalchemy.exc import SQLAlchemyError

from app.auth import InvalidAccessToken, OIDCConfigurationError, verify_access_token
from app.database import AsyncSessionLocal
from app.models import Permission, RolePermission, Tenant, User, UserIdentity, UserRole
from app.tenant_context import set_tenant_context_async

bearer_scheme = HTTPBearer(auto_error=False)


@dataclass(frozen=True)
class Principal:
    user_id: UUID
    tenant_id: UUID
    issuer: str
    subject: str
    permissions: frozenset[str]


async def get_current_principal(
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer_scheme)],
) -> Principal:
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(
            status_code=401,
            detail="Bearer authentication required",
            headers={"WWW-Authenticate": "Bearer"},
        )

    try:
        verified = await verify_access_token(credentials.credentials)
    except OIDCConfigurationError as exc:
        raise HTTPException(status_code=503, detail="OIDC authentication is not configured") from exc
    except InvalidAccessToken as exc:
        raise HTTPException(
            status_code=401,
            detail="Invalid access token",
            headers={"WWW-Authenticate": "Bearer"},
        ) from exc

    if AsyncSessionLocal is None:
        raise HTTPException(status_code=503, detail="database is not configured")

    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, verified.tenant_id)
            identity_query = (
                select(User.id, User.is_active, Tenant.is_active.label("tenant_is_active"))
                .join(Tenant, Tenant.id == User.tenant_id)
                .join(
                    UserIdentity,
                    and_(
                        UserIdentity.tenant_id == User.tenant_id,
                        UserIdentity.user_id == User.id,
                    ),
                )
                .where(
                    UserIdentity.tenant_id == verified.tenant_id,
                    UserIdentity.issuer == verified.issuer,
                    UserIdentity.subject == verified.subject,
                )
            )
            identity = (await session.execute(identity_query)).one_or_none()
            if identity is None:
                raise HTTPException(status_code=401, detail="Identity is not registered")
            if not identity.is_active:
                raise HTTPException(status_code=403, detail="User account is inactive")
            if not identity.tenant_is_active:
                raise HTTPException(status_code=403, detail="Tenant account is inactive")

            permission_query = (
                select(Permission.code)
                .select_from(UserRole)
                .join(
                    RolePermission,
                    and_(
                        RolePermission.tenant_id == UserRole.tenant_id,
                        RolePermission.role_id == UserRole.role_id,
                    ),
                )
                .join(Permission, Permission.id == RolePermission.permission_id)
                .where(
                    UserRole.tenant_id == verified.tenant_id,
                    UserRole.user_id == identity.id,
                )
            )
            permissions = frozenset((await session.scalars(permission_query)).all())
            return Principal(
                user_id=identity.id,
                tenant_id=verified.tenant_id,
                issuer=verified.issuer,
                subject=verified.subject,
                permissions=permissions,
            )
    except SQLAlchemyError as exc:
        raise HTTPException(status_code=503, detail="identity store unavailable") from exc


def require_permission(permission_code: str):
    """Build a fail-closed dependency for a specific RBAC permission."""
    if not permission_code or not permission_code.strip():
        raise ValueError("permission_code must be non-empty")

    async def permission_dependency(
        principal: Annotated[Principal, Depends(get_current_principal)],
    ) -> Principal:
        if permission_code not in principal.permissions:
            raise HTTPException(status_code=403, detail="Permission denied")
        return principal

    return permission_dependency

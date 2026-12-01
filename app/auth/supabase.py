"""Verify Supabase Auth access tokens for FastAPI routes."""

from functools import lru_cache
import os
from typing import Any

import jwt
from fastapi import Depends, HTTPException, status
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from jwt import PyJWKClient
from jwt.exceptions import PyJWTError

_bearer = HTTPBearer(auto_error=False)
_ALLOWED_ALGORITHMS = ["ES256", "RS256"]


@lru_cache(maxsize=1)
def _jwks_client() -> PyJWKClient:
    jwks_url = os.getenv("SUPABASE_JWKS_URL")
    if not jwks_url:
        project_url = os.getenv("SUPABASE_URL", "").rstrip("/")
        if project_url:
            jwks_url = f"{project_url}/auth/v1/.well-known/jwks.json"
    if not jwks_url:
        raise RuntimeError("SUPABASE_URL or SUPABASE_JWKS_URL must be configured")
    return PyJWKClient(jwks_url, cache_jwk_set=True, lifespan=600)


def get_current_user(
    credentials: HTTPAuthorizationCredentials | None = Depends(_bearer),
) -> dict[str, Any]:
    """Return verified JWT claims; reject missing, invalid, or misconfigured auth."""
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Bearer access token required",
            headers={"WWW-Authenticate": "Bearer"},
        )

    project_url = os.getenv("SUPABASE_URL", "").rstrip("/")
    if not project_url:
        raise HTTPException(
            status_code=status.HTTP_503_SERVICE_UNAVAILABLE,
            detail="Supabase authentication is not configured",
        )

    try:
        signing_key = _jwks_client().get_signing_key_from_jwt(credentials.credentials)
        claims = jwt.decode(
            credentials.credentials,
            signing_key.key,
            algorithms=_ALLOWED_ALGORITHMS,
            audience="authenticated",
            issuer=f"{project_url}/auth/v1",
            options={"require": ["exp", "iss", "sub", "aud"]},
        )
    except RuntimeError as exc:
        raise HTTPException(
            status_code=status.HTTP_503_SERVICE_UNAVAILABLE,
            detail="Supabase authentication is not configured",
        ) from exc
    except (PyJWTError, Exception) as exc:
        # Fail closed for invalid tokens and JWKS/network failures; do not expose details.
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Invalid or expired access token",
            headers={"WWW-Authenticate": "Bearer"},
        ) from exc

    return claims

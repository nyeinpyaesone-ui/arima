"""HTTP entry point for the ARIMA API foundation."""

from fastapi import Depends, FastAPI

from app.auth import get_current_user
from app.auth.supabase import get_current_user as get_current_user_claims

APP_VERSION = "1.0.0"

app = FastAPI(
    title="ARIMA Operations Platform API",
    version=APP_VERSION,
    description="Independent API foundation for the ARIMA enterprise operations platform.",
)


@app.get("/", tags=["system"])
async def root() -> dict[str, str]:
    return {
        "name": "ARIMA Operations Platform API",
        "version": APP_VERSION,
        "status": "foundation",
    }


@app.get("/health/live", tags=["health"])
async def liveness() -> dict[str, str]:
    return {"status": "alive"}


@app.get("/health/ready", tags=["health"])
async def readiness() -> dict[str, str]:
    # This first increment has no external runtime dependencies.
    return {"status": "ready"}


@app.get("/api/v1/me", tags=["auth"])
async def read_current_user(
    current_user: dict = Depends(get_current_user),
) -> dict:
    """Return the identity associated with a verified Supabase access token."""
    return current_user


@app.get("/api/v1/auth/me", tags=["auth"])
async def current_user(claims: dict = Depends(get_current_user_claims)) -> dict[str, str | None]:
    """Return a minimal identity view for the verified Supabase session."""
    return {
        "id": claims["sub"],
        "email": claims.get("email"),
        "role": claims.get("role"),
    }

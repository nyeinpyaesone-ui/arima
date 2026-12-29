"""HTTP entry point for the ARIMA API foundation."""

import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException
from sqlalchemy.exc import SQLAlchemyError

from app.database import check_database, engine
from app.dependencies import Principal, get_current_principal
from app.finance import router as accounting_router
from app.inventory import router as inventory_router
from app.employee import router as employee_router

APP_VERSION = "1.0.0"


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    yield
    if engine is not None:
        await engine.dispose()


app = FastAPI(
    lifespan=lifespan,
    title="ARIMA Operations Platform API",
    version=APP_VERSION,
    description="Independent API foundation for the ARIMA enterprise operations platform.",
)

app.include_router(accounting_router, prefix="/api/v1/accounting")
app.include_router(inventory_router, prefix="/api/v1/inventory")
app.include_router(employee_router, prefix="/api/v1/employee")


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
    if os.getenv("DATABASE_URL"):
        try:
            if not await check_database():
                raise HTTPException(status_code=503, detail="database unavailable")
        except SQLAlchemyError as exc:
            raise HTTPException(status_code=503, detail="database unavailable") from exc
    return {"status": "ready"}


@app.get("/api/v1/me", tags=["auth"])
async def current_user(
    principal: Annotated[Principal, Depends(get_current_principal)],
) -> dict[str, object]:
    return {
        "user_id": str(principal.user_id),
        "tenant_id": str(principal.tenant_id),
        "permissions": sorted(principal.permissions),
    }

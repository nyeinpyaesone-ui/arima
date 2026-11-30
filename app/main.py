"""HTTP entry point for the ARIMA API foundation."""

from fastapi import FastAPI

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

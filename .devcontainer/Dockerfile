FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1

# The upstream image may include a Yarn APT source whose signing key is absent.
# ARIMA does not require Yarn; remove only that stale source before updating APT.
RUN find /etc/apt -type f \( -name '*.list' -o -name '*.sources' \) \
        -exec grep -l 'dl.yarnpkg.com' {} + \
        | xargs -r rm -f \
    && apt-get update \
    && apt-get install -y --no-install-recommends postgresql-client git curl ca-certificates \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /workspaces/arima

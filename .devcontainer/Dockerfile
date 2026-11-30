FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PATH="/home/vscode/.local/bin:${PATH}"

USER root
RUN set -eux; \
    for source in /etc/apt/sources.list.d/*; do \
      if [ -f "$source" ] && grep -q "dl.yarnpkg.com" "$source"; then rm -f "$source"; fi; \
    done; \
    if [ -f /etc/apt/sources.list ]; then sed -i '\|dl.yarnpkg.com|d' /etc/apt/sources.list; fi; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates postgresql-client; \
    rm -rf /var/lib/apt/lists/*

WORKDIR /workspaces/arima

FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm

USER root

# The upstream image may carry an expired Yarn apt source. It is not needed
# for this workspace; remove only that source before refreshing package lists.
RUN for source in /etc/apt/sources.list.d/*; do \
        if grep -q "dl.yarnpkg.com/debian" "$source"; then rm -f "$source"; fi; \
    done \
    && apt-get update \
    && apt-get install --yes --no-install-recommends postgresql-client \
    && rm -rf /var/lib/apt/lists/*

USER vscode

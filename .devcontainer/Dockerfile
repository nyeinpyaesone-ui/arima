FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm

USER root

RUN apt-get update \
    && apt-get install --yes --no-install-recommends postgresql-client \
    && rm -rf /var/lib/apt/lists/*

USER vscode

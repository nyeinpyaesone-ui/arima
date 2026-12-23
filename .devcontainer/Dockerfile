FROM docker.io/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS rust-toolchain

ARG CACHE_BUST=2026122303
FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm@sha256:7876580dc67fd460fd962f004cbeb480027e9bbc0657096f1087db11f9eaff39

COPY --from=rust-toolchain /usr/local/cargo /usr/local/cargo
COPY --from=rust-toolchain /usr/local/rustup /usr/local/rustup
ENV CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:${PATH}

USER root

# The upstream image may carry an expired Yarn apt source. It is not needed
# for this workspace; remove only that source before refreshing package lists.
RUN for source in /etc/apt/sources.list.d/*; do \
        if grep -q "dl.yarnpkg.com/debian" "$source"; then rm -f "$source"; fi; \
    done \
    && apt-get update \
    && apt-get install --yes --no-install-recommends postgresql-client \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && chown -R vscode:vscode /usr/local/cargo /usr/local/rustup

USER vscode

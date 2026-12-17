FROM public.ecr.aws/docker/library/rust:1.100.1-bookworm AS rust-toolchain

FROM mcr.microsoft.com/devcontainers/python:1-3.12-bookworm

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

# syntax=docker/dockerfile:1.7
FROM rust:1.88.0-bookworm AS builder

WORKDIR /workspace
ARG TARGETARCH

COPY rust-api/ ./rust-api/

RUN --mount=type=cache,id=arima-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=arima-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=arima-cargo-target-${TARGETARCH},target=/workspace/rust-api/target,sharing=locked \
    if [ -f rust-api/Cargo.lock ]; then \
      cargo build --manifest-path rust-api/Cargo.toml --release --locked; \
    else \
      cargo build --manifest-path rust-api/Cargo.toml --release; \
    fi \
    && install -D rust-api/target/release/arima-api /out/arima-api

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 arima \
    && useradd --system --uid 10001 --gid arima --no-create-home --shell /usr/sbin/nologin arima

COPY --from=builder --chown=10001:10001 /out/arima-api /usr/local/bin/arima-api

USER 10001:10001
ENV PORT=10000 \
    RUST_LOG=info
EXPOSE 10000
ENTRYPOINT ["/usr/local/bin/arima-api"]

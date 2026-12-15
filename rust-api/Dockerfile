# Multi-stage Rust API image. Build from the repository root:
# docker build -f rust-api/Dockerfile -t arima-rust-api .
FROM rust:1.100.1-bookworm AS builder
WORKDIR /workspace

COPY rust-api/Cargo.toml rust-api/Cargo.toml
COPY rust-api/Cargo.lock rust-api/Cargo.lock
COPY rust-api/src rust-api/src
COPY web ./web
RUN cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api

FROM debian:bookworm-slim AS runtime
ARG OCI_VERSION=dev
ARG OCI_REVISION=unknown
ARG OCI_CREATED=unknown
LABEL org.opencontainers.image.source="https://github.com/nyeinpyaesone-ui/arima" \
      org.opencontainers.image.version="${OCI_VERSION}" \
      org.opencontainers.image.revision="${OCI_REVISION}" \
      org.opencontainers.image.created="${OCI_CREATED}" \
      org.opencontainers.image.title="ARIMA Rust API" \
      org.opencontainers.image.description="ARIMA Operations Platform Rust API"
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 arima \
    && useradd --system --uid 10001 --gid arima --no-create-home --shell /usr/sbin/nologin arima

COPY --from=builder /workspace/rust-api/target/release/arima-api /usr/local/bin/arima-api
USER 10001:10001
ENV PORT=10000 \
    RUST_LOG=info
EXPOSE 10000
ENTRYPOINT ["/usr/local/bin/arima-api"]

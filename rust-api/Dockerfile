# Multi-stage Rust API image. Build from the repository root:
# docker build -f rust-api/Dockerfile -t arima-rust-api .
FROM public.ecr.aws/docker/library/rust:1.100.1-bookworm AS builder
WORKDIR /workspace

COPY rust-api/Cargo.toml rust-api/Cargo.toml
COPY rust-api/Cargo.lock rust-api/Cargo.lock
COPY rust-api/src rust-api/src
COPY web ./web
RUN cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api

FROM public.ecr.aws/docker/library/debian:bookworm-slim AS runtime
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

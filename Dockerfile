# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /app

# Cache dependency compilation separately from workspace sources.
COPY Cargo.toml Cargo.lock* ./
COPY crates/bitop-core/Cargo.toml crates/bitop-core/Cargo.toml
COPY crates/bitop-mcp/Cargo.toml crates/bitop-mcp/Cargo.toml
COPY crates/bitop-web/Cargo.toml crates/bitop-web/Cargo.toml
COPY crates/bitop-server/Cargo.toml crates/bitop-server/Cargo.toml

RUN mkdir -p crates/bitop-core/src crates/bitop-mcp/src crates/bitop-web/src crates/bitop-server/src \
    && echo "pub fn _dummy() {}" > crates/bitop-core/src/lib.rs \
    && echo "pub fn _dummy() {}" > crates/bitop-mcp/src/lib.rs \
    && echo "pub fn _dummy() {}" > crates/bitop-web/src/lib.rs \
    && echo "pub fn _dummy() {}" > crates/bitop-server/src/lib.rs \
    && echo "fn main() {}" > crates/bitop-server/src/main.rs \
    && cargo build --release --bin bitop-server \
    && rm -rf crates/bitop-core/src crates/bitop-mcp/src crates/bitop-web/src crates/bitop-server/src

COPY crates crates
RUN touch crates/bitop-core/src/lib.rs crates/bitop-mcp/src/lib.rs crates/bitop-web/src/lib.rs crates/bitop-server/src/lib.rs crates/bitop-server/src/main.rs \
    && cargo build --release --bin bitop-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 bitop \
    && useradd --uid 10001 --gid 10001 --create-home --shell /usr/sbin/nologin bitop \
    && mkdir -p /data/vault \
    && chown -R bitop:bitop /data

COPY --from=builder /app/target/release/bitop-server /usr/local/bin/bitop-server

USER 10001:10001
WORKDIR /data

ENV BITOP_VAULT_PATH=/data/vault \
    BITOP_BIND_ADDR=0.0.0.0:8080 \
    BITOP_JSON_LOGS=true \
    BITOP_WATCH=true

EXPOSE 8080
VOLUME ["/data/vault"]

ENTRYPOINT ["/usr/local/bin/bitop-server"]

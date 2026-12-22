# Build stage
FROM rust:1-slim-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

RUN cargo build --release --bin geopro --bin geopro-server

# Runtime stage
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/geopro /usr/local/bin/geopro
COPY --from=builder /app/target/release/geopro-server /usr/local/bin/geopro-server
COPY interface ./interface
COPY dados ./dados

ENV GEOPRO_HOST=0.0.0.0
ENV GEOPRO_PORT=8080
EXPOSE 8080

CMD ["geopro-server"]

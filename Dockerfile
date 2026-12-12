# Stage 1: Build Vue 3 Web Admin UI
FROM node:22-bookworm-slim AS web-builder
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# Stage 2: Build Rust Server Binary (with BuildKit cache mounts to save disk & speed up builds)
FROM rust:1-bookworm AS rust-builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY migrations ./migrations
COPY migrations-postgres ./migrations-postgres
COPY crates/core ./crates/core
COPY crates/server-docker ./crates/server-docker
ARG TELEOPS_BUILD_VERSION=0.1.1
ARG TAGEBOT_BUILD_VERSION=${TELEOPS_BUILD_VERSION}
ENV TAGEBOT_BUILD_VERSION=${TAGEBOT_BUILD_VERSION}
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo test --locked --lib --package tagebot-core && \
    cargo build --locked --release --bin tagebot-server && \
    cp /app/target/release/tagebot-server /app/tagebot-server-bin

# Stage 3: Minimal Runtime Image
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app

COPY --from=rust-builder /app/tagebot-server-bin /app/tagebot-server
# Existing containers keep their original Cmd when an upgrade manager recreates
# them, so retain the old executable path as a compatibility entrypoint.
RUN ln -s /app/tagebot-server /app/teleops-server && test -x /app/teleops-server
COPY --from=web-builder /app/web/dist /app/web/dist

RUN mkdir -p /app/data

ENV LISTEN_ADDR=0.0.0.0:8080
ENV DATABASE_URL=sqlite:///app/data/teleops.db
ENV STATIC_DIR=/app/web/dist
ENV RUST_LOG=info

EXPOSE 8080
VOLUME ["/app/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

CMD ["/app/tagebot-server"]

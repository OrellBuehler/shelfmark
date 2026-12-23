# syntax=docker/dockerfile:1

FROM oven/bun:1.4 AS bun

FROM node:22-bookworm-slim AS frontend
COPY --from=bun /usr/local/bin/bun /usr/local/bin/bun
WORKDIR /src
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY vite.config.js tsconfig.json ./
COPY static static
COPY src src
RUN bun run build

FROM rust:1.96-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY src-tauri src-tauri
ARG CARGO_PROFILE_SERVER_LTO CARGO_PROFILE_SERVER_OPT_LEVEL
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --profile server -p shelfmark-server \
    && cp target/server/shelfmark-server /usr/local/bin/shelfmark-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --user-group --home-dir /data --no-create-home --shell /usr/sbin/nologin shelfmark \
    && mkdir -p /library /data /audiobooks /app \
    && chown shelfmark:shelfmark /library /data /audiobooks
COPY --from=frontend /src/build /app/build
COPY --from=server /usr/local/bin/shelfmark-server /usr/local/bin/shelfmark-server
ENV SHELFMARK_LIBRARY=/library \
    SHELFMARK_DATA_DIR=/data \
    SHELFMARK_MEDIA_ROOTS=/audiobooks \
    SHELFMARK_BIND=0.0.0.0:8080 \
    SHELFMARK_STATIC_DIR=/app/build
USER shelfmark
VOLUME ["/library", "/data", "/audiobooks"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s \
    CMD curl -fsS "http://127.0.0.1:${SHELFMARK_BIND##*:}/api/session" > /dev/null || exit 1
ENTRYPOINT ["shelfmark-server"]

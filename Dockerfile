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

FROM debian:bookworm-slim AS ffmpeg
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev make nasm xz-utils
WORKDIR /src
RUN curl -fsSLo ffmpeg.tar.xz https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz \
    && echo "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433  ffmpeg.tar.xz" | sha256sum -c \
    && tar xf ffmpeg.tar.xz --strip-components=1 \
    && ./configure --disable-everything --disable-autodetect --disable-doc --disable-debug --disable-network \
        --disable-ffplay --disable-ffprobe --disable-avdevice \
        --enable-protocol=file,pipe \
        --enable-demuxer=mp3,mov,pcm_s16le \
        --enable-parser=mpegaudio,aac,ac3 \
        --enable-decoder=mp3float,aac,alac,ac3,eac3,pcm_s16le \
        --enable-encoder=aac,pcm_s16le \
        --enable-muxer=ipod,pcm_s16le \
        --enable-filter=aresample \
    && make -j"$(nproc)" ffmpeg \
    && cp ffmpeg /usr/local/bin/ffmpeg

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --user-group --home-dir /data --no-create-home --shell /usr/sbin/nologin shelfmark \
    && mkdir -p /library /data /audiobooks /app \
    && chown shelfmark:shelfmark /library /data /audiobooks
COPY --from=frontend /src/build /app/build
COPY --from=ffmpeg /usr/local/bin/ffmpeg /usr/local/bin/ffmpeg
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

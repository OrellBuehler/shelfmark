FROM debian:bookworm-slim AS library
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg python3
COPY books.json fill.py /demo/
RUN python3 /demo/fill.py fetch /demo
RUN find /demo/audiobooks -name '*.mp3' -print0 | xargs -0 -P 4 -I {} sh -c \
    'ffmpeg -v error -nostdin -i "$1" -metadata comment= -ac 1 -b:a 32k "$1.mp3" && mv "$1.mp3" "$1"' _ {}

FROM ghcr.io/orellbuehler/shelfmark:latest
USER root
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3-minimal libpython3-stdlib \
    && rm -rf /var/lib/apt/lists/*
COPY --from=library /demo /demo
COPY start.sh /demo/
USER shelfmark
ENV SHELFMARK_LIBRARY=/tmp/demo/library \
    SHELFMARK_DATA_DIR=/tmp/demo/data \
    SHELFMARK_MEDIA_ROOTS=/demo/audiobooks \
    SHELFMARK_BIND=0.0.0.0:8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --start-interval=2s \
    CMD test -f /tmp/demo/filled && curl -fsS -o /dev/null http://127.0.0.1:8080/api/session
ENTRYPOINT ["/demo/start.sh"]

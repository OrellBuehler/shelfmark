ARG UBUNTU
FROM ubuntu:${UBUNTU}
RUN apt-get update \
    && apt-get install -y --no-install-recommends libsdl2-2.0-0 python3 xauth xvfb \
    && rm -rf /var/lib/apt/lists/*
USER nobody

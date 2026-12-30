#!/bin/sh
set -e
rm -rf /tmp/demo
mkdir -p "$SHELFMARK_LIBRARY" "$SHELFMARK_DATA_DIR"
{
  curl -fsS -o /dev/null --retry 60 --retry-delay 1 --retry-connrefused http://127.0.0.1:8080/api/session &&
    python3 /demo/fill.py fill /demo http://127.0.0.1:8080 &&
    touch /tmp/demo/filled || kill $$
} &
exec timeout 7d shelfmark-server

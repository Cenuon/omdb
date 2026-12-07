#!/bin/sh
# Runs the upstream omdb-web web service for development.
# The desktop app links omdb-core into its own process and does not use it.
cd "$(dirname "$0")/../.." || exit 1

if [ ! -x ./target/release/omdb-web ]; then
  echo "omdb-web backend not found at ./target/release/omdb-web" >&2
  echo "Build it first:" >&2
  echo "  make build-backend" >&2
  echo "or:" >&2
  echo "  cargo build --release -p omdb-web --no-default-features --features duckdb-sidecar,dynamodb,mq-admin,omdb-core/sqlite-bundled" >&2
  exit 1
fi

export OMDB_PORT=4225
export OMDB_BIND_ADDR=127.0.0.1
export OMDB_DISABLE_PASSWORD=1
export OMDB_DATA_DIR="$PWD/apps/desktop-gpui/.omdb-web-data"

# exec so callers that track this script's PID (see dev.sh) actually signal omdb-web.
exec ./target/release/omdb-web

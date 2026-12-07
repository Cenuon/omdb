#!/bin/sh
# Run the GPUI desktop app in release mode.
#
# The database layer is linked into the app process (`src/backend.rs`), so
# there is no backend to start and no port to wait for.
set -eu
cd "$(dirname "$0")" || exit 1
cargo run --release

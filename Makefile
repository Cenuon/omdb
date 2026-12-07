.DEFAULT_GOAL := dev

GPUI_DIR ?= apps/desktop-gpui

.PHONY: help dev dev-backend build build-backend package-macos clean cargo-check-fast cargo-test-fast

help:
	@printf '%s\n' 'Omdb development targets:'
	@printf '%s\n' ''
	@printf '%s\n' 'App:'
	@printf '  %-23s %s\n' 'make' 'Run the GPUI desktop app (release build)'
	@printf '  %-23s %s\n' 'make dev' 'Run the GPUI desktop app (release build)'
	@printf '  %-23s %s\n' 'make dev-backend' 'Run the optional omdb-web service (127.0.0.1:4225)'
	@printf '  %-23s %s\n' 'make build-backend' 'Build the optional omdb-web release binary'
	@printf '  %-23s %s\n' 'make build' 'Build the GPUI desktop app'
	@printf '  %-23s %s\n' 'make package-macos' 'Build a macOS .app, .dmg, and zip'
	@printf '  %-23s %s\n' 'make clean' 'Remove local Rust build artifacts and caches'
	@printf '%s\n' ''
	@printf '%s\n' 'Checks:'
	@printf '  %-23s %s\n' 'make cargo-check-fast' 'Run Rust check without default features'
	@printf '  %-23s %s\n' 'make cargo-test-fast' 'Run Rust tests without default features'
	@printf '%s\n' ''

build-backend:
	cargo build --release -p omdb-web --no-default-features --features duckdb-sidecar,dynamodb,mq-admin,omdb-core/sqlite-bundled

dev:
	sh $(GPUI_DIR)/dev.sh

dev-backend: build-backend
	sh $(GPUI_DIR)/run-backend.sh

build:
	cd $(GPUI_DIR) && cargo build --release

package-macos: build
	sh $(GPUI_DIR)/scripts/package-macos.sh

clean:
	cargo clean
	cd $(GPUI_DIR) && cargo clean

cargo-check-fast:
	cargo check --no-default-features --features sqlite-bundled

cargo-test-fast:
	RUST_MIN_STACK=8388608 cargo nextest run --no-default-features --features sqlite-bundled --no-fail-fast
	RUST_MIN_STACK=8388608 cargo test --doc --no-default-features --features sqlite-bundled

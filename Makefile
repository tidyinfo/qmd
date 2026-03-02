# Makefile for qmd

.PHONY: all build test clippy fmt doc udeps clean

all: build test clippy

# Build release binary
build:
	export AWS_LC_SYS_NO_PREFIX=1 && \
	export CFLAGS="-fno-builtin-memcmp" && \
	cargo build --release

# Run unit tests
test:
	cargo test

# Run integration test (requires compiled binary)
integration-test: build
	./tests/integration_test.sh ./target/release/qmd

# Run Clippy linter
clippy:
	cargo clippy --all-targets -- -D warnings

# Format code
fmt:
	cargo fmt

# Check formatting (CI)
fmt-check:
	cargo fmt -- --check

# Generate and open docs
doc:
	cargo doc --no-deps --open

# Check unused dependencies (requires cargo-udeps + nightly)
udeps:
	cargo +nightly udeps

# Remove build artifacts
clean:
	cargo clean

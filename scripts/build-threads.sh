#!/usr/bin/env bash
set -euo pipefail

TOOLCHAIN=nightly-2025-11-20

cd "$(dirname "$0")/.."
rustup toolchain install "$TOOLCHAIN" --profile minimal --component rust-src
rustup target add wasm32-unknown-unknown --toolchain "$TOOLCHAIN"

RUSTUP_TOOLCHAIN="$TOOLCHAIN" \
CARGO_BUILD_TARGET=wasm32-unknown-unknown \
RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+simd128 -C link-arg=--shared-memory -C link-arg=--max-memory=4294967296 -C link-arg=--import-memory -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base" \
wasm-pack build crates/core --target web --out-dir pkg-threads -- --features "threads${FEATURES:+,$FEATURES}" -Z build-std=std,panic_abort

#!/bin/sh
# Builds the engine module of variant D1 in both worlds into build/ (question 12).
# Needs: the target wasm32-wasip2 of the pinned Rust, wasi-sdk 34 (WASI_SDK, default: the one of the owner's machine).
set -eu
cd "$(dirname "$0")/.."
: "${WASI_SDK:=/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}"
export WASI_SDK
# The same bytes on any machine and in any target directory (question 12): no absolute paths of the
# registry or of the checkout in the module. The C code of QuickJS is built without assertions, so
# `__FILE__` of its OUT_DIR is not in it either (rquickjs feature `disable-assertions`).
REGISTRY="${CARGO_HOME:-$HOME/.cargo}/registry/src"
RUSTFLAGS="--remap-path-prefix=$REGISTRY=registry --remap-path-prefix=$(pwd)=engine"
export RUSTFLAGS
mkdir -p build
(cd guest && cargo build --release --target wasm32-wasip2 --locked)
cp guest/target/wasm32-wasip2/release/webcyclone_stage4_engine_guest.wasm build/engine-sync.wasm
(cd guest && cargo build --release --target wasm32-wasip2 --locked --features async-world)
cp guest/target/wasm32-wasip2/release/webcyclone_stage4_engine_guest.wasm build/engine-async.wasm
ls -l build/engine-sync.wasm build/engine-async.wasm
shasum -a 256 build/engine-sync.wasm build/engine-async.wasm

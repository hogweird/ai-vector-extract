#!/bin/sh
# Build the wasm module into web/pkg. Needs the wasm32-unknown-unknown target and
# wasm-bindgen-cli 0.2.100 (same version as the crate, they have to match).
set -e
cd "$(dirname "$0")/.."
cargo build -p aivx-wasm --target wasm32-unknown-unknown --profile wasm-release
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
    target/wasm32-unknown-unknown/wasm-release/aivx_wasm.wasm
ls -l web/pkg

#!/bin/sh
# Builds package/inventory, the folder that a Stube server loads.
set -eu
cd "$(dirname "$0")"
cargo build --release --locked --target wasm32-unknown-unknown
mkdir -p package/inventory
cp module.toml package/inventory/
wasm-tools component new \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/stube_inventory_example.wasm" \
  -o package/inventory/module.wasm

# Components for the tests

`contract-1.63.wasm` was built from `../guest` for module contract 1.63, the first version that a module from outside can use: 1.62 had a `wasm-module` world, but no server that loads it. Do not rebuild it for a later contract: the tests load it on every later version to prove that installed modules keep working.

To build one from the source, for example to add a component for a new contract version:

```bash
cd server/crates/stube-wasm/tests/guest
rustup target add wasm32-unknown-unknown
cargo build --release --locked --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/stube_wasm_test_guest.wasm \
  -o ../components/contract-<version>.wasm
```

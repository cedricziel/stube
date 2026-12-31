//! The host side of the `wasm-module` world, generated from the published WIT files.

wasmtime::component::bindgen!({
    world: "wasm-module",
    path: "../stube-sdk/wit",
    imports: { default: trappable },
    exports: { default: async },
    with: {
        "stube:core/call-context.call-ctx": crate::state::Call,
        "stube:core/records.collection": crate::state::Collection,
        "stube:core/records.snapshot": crate::state::Snapshot,
    },
});

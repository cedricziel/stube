//! The host side of the `wasm-module` world, generated from the published WIT files.

wasmtime::component::bindgen!({
    world: "wasm-module",
    path: "../stube-sdk/wit",
    imports: {
        "stube:core/records": async | trappable,
        "stube:core/records.[method]snapshot.schema": trappable,
        "stube:core/records.[drop]snapshot": trappable,
        "stube:core/records.[drop]collection": trappable,
        default: trappable,
    },
    exports: { default: async },
    with: {
        "stube:core/call-context.call-ctx": crate::state::Call,
        "stube:core/records.collection": crate::records::Collection,
        "stube:core/records.snapshot": crate::records::Snapshot,
    },
});

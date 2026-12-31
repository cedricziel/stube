# Cargo dependency ownership

The root `Cargo.toml` owns external dependency versions and sources for the Rust workspace. It also owns paths for internal crates that other workspace members use. Member manifests name those dependencies with `workspace = true` and keep consumer-specific options beside the crate that uses them.

## Shared feature baselines

Only features that define common Stube data types belong in `[workspace.dependencies]`:

- `serde/derive` lets crates derive the shared serialization traits.
- `uuid/std` gives UUID values their standard library support.
- `sqlx` disables its default features. Each consumer selects its database, runtime, and TLS features.

`stube-sdk` enables `uuid/v7` because its ID constructors generate UUIDv7 values. Crates that call `Uuid::now_v7` directly also enable `v7` on their own UUID dependency. Put test-only uses under dev-dependencies.

`stube-sdk` enables `sqlx/time` because it re-exports SQLx for modules and exposes `time::OffsetDateTime` in that contract. A module that uses the SDK's SQLx re-export can therefore bind and decode Stube timestamps. Keep that feature with the SDK dependency rather than enabling it for every direct SQLx user.

Keep other features beside their consumers. For example, `stube-blobs` selects the S3-compatible `object_store` backend, reqwest's no-provider TLS feature, and the ring provider. Its direct reqwest feature is required because the object-store dependency's `aws-base` feature does not activate TLS on its own. `stube-ml` selects ONNX downloads, native TLS, and the `onig` tokenizer backend. `stube` selects the OTLP gRPC and ring TLS features. Test-only features belong in dev-dependencies.

The self-dependencies in `stube-blobs`, `stube-db`, and `stube-identity` are deliberate. Cargo uses them to enable each crate's `testing` feature for its own tests. Keep these `path = "."` entries in dev-dependencies.

## Review feature changes

The architecture check rejects direct dependency versions and paths, unapproved features in workspace dependencies, and workspace-wide default-feature changes. It cannot determine which APIs a crate calls or whether a backend is needed at runtime. Review those choices from the source and the resolved graph.

Run `cargo tree -e features -p <crate>` for each affected crate. Do not rely on `cargo tree --workspace` alone because workspace builds unify features across selected members. Then build each affected crate on its own. A workspace build can hide a missing feature in one crate because another member enables it.

Keep SQLx runtime and TLS features, storage backends, ML runtimes, and test features local to their consumers. Add a workspace baseline only when every direct user needs it, then update `WORKSPACE_FEATURES` or `WORKSPACE_DEFAULT_FEATURES_FALSE` in `scripts/check-architecture.py` and explain the reason here.

## Keep one version of shared crates

`make deny` fails when Cargo locks a second version of a crate that `deny.toml` marks with `deny-multiple-versions`, such as `http` or `tokio`. Run `cargo tree -d -i <crate>` to see which dependency brings it in, then move to a release that accepts the same version. If there is none, wait with the update. Other duplicates only cause a warning.

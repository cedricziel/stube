# Proposal

## Why

Most Rust member manifests declare external versions and internal paths directly, so dependency updates and feature choices can drift across crates. The workspace also enables SQLx time and UUIDv7 features for every consumer, even though those choices belong with the crates that expose or use them.

## What Changes

- Centralize external dependency versions and applicable internal crate paths in `[workspace.dependencies]`.
- Keep member-specific features, optionality, default-feature choices, and target conditions in member manifests.
- Restrict shared features to documented baselines and add architecture checks for ownership and feature scope.
- Document the feature decisions that require source and resolved-graph review.

This is cross-cutting Rust build policy, not a core or module capability. It adds no REST endpoints, MCP tools, database objects, or data migrations. No external standard applies to Cargo workspace ownership.

## Capabilities

### New Capabilities

None. This change only updates build configuration and enforcement.

### Modified Capabilities

None. No product behavior changes.

## Impact

The change affects the workspace `Cargo.toml`, Rust member manifests, `scripts/check-architecture.py`, its Python fixtures, and contributor documentation. It does not change crate APIs, module contracts, user data, or runtime behavior.

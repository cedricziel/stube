# Design

## Context

See [proposal.md](proposal.md) for the motivation. The workspace already centralizes several dependencies, but most member manifests still own versions. Cargo feature unification can hide missing features when multiple workspace crates build together.

## Goals / Non-Goals

**Goals:**

- Give each external dependency version and source one workspace declaration.
- Give each internal dependency path one workspace declaration, except a crate's own dev-dependency used to enable test-only APIs.
- Keep specialized features with their consumers and validate crates in isolation.
- Make ownership violations fail through the existing architecture check in `make check`.

**Non-Goals:**

- Change runtime behavior, dependency versions, published crate requirements, API contracts, schemas, or client artifacts.
- Infer feature requirements from Rust source with a static manifest check.

## Decisions

### Centralize sources and versions, not consumer options

Declare external versions and aliases in the root workspace table. Declare internal crate paths there when another member depends on the crate. Members use `workspace = true` and retain local features, `optional`, and `default-features` values. Keep self-path dev-dependencies because they enable a crate's `testing` feature for its own tests.

An alternative is to centralize only dependencies used by several crates. That leaves single-use dependencies with a second ownership rule and makes later reuse a source of drift, so every direct external dependency uses the workspace table.

### Limit workspace feature additions

Keep Serde derive and UUID standard-library support at workspace scope. Disable SQLx default features in the workspace so consumers select their backend features. `stube-sdk` enables SQLx time support because its public database re-export and timestamp types require it. The SDK also enables UUIDv7 for its ID constructors. Crates that directly call UUIDv7 constructors enable that feature on their own UUID dependency. Storage backends, ML runtimes, TLS, and test features stay with their consumers.

The static check enforces the shared-feature allowlist and rejects direct member versions and paths. It cannot determine which Rust APIs a crate uses. Review feature changes with `cargo tree -e features -p <crate>` and standalone crate builds.

### Reuse the architecture check

Extend `scripts/check-architecture.py`, which already runs from `make check`, to inspect Cargo manifests. Add allowed and denied fixtures to its existing Python test module. Diagnostics name the member, dependency, and required workspace declaration.

## Risks / Trade-offs

- A crate may rely on another workspace member to enable a feature → inspect per-crate feature graphs and build affected crates in isolation.
- A future workspace-wide feature may be appropriate → update the explicit allowlist and document the reason in `docs/cargo-dependencies.md`.

## Migration Plan

This change only edits build metadata and checks. Cargo resolves the same versions and keeps specialized features at their current consumers, except SQLx time and UUIDv7, which move from workspace scope to their SDK or direct consumers. No schema or data rollback is required. Revert the dependency and check changes together if the standalone builds fail.

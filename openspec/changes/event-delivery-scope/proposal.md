# Proposal

## Why

Household event handlers receive a transaction that the host opened with an event scope, but the SDK does not expose that scope to the handler. This prevents modules from using the supported scoped authorization operations for event-driven lifecycle changes; Photos currently reaches for a host-only constructor and fails the standalone module architecture check.

## What Changes

- Expose the exact host-minted household scope through the trusted event delivery context.
- Keep scope construction host-only and make the scope an opaque capability at the Rust and WIT boundaries.
- Return no household scope for instance-scope deliveries, which are reserved for core subscribers.
- Update the event host and module authoring guidance to use and document the delivered scope.

## Capabilities

### New Capabilities

- `event-delivery-context`: a household event handler can access the host-minted scope associated with its delivery transaction, while instance deliveries expose no household scope.

### Modified Capabilities

None. The repository has no synchronized `openspec/specs` capabilities yet; this change adds a focused contract alongside the existing event-bus design.

## Impact

This is a core and SDK cross-cutting security contract: modules that perform scoped authorization during event handling can use it without depending on core internals or enabling `core-mint`. The Rust `DeliveryTx` API, `stube-jobs` delivery constructors, the SDK WIT event-handler mapping, and `stube-module` skill are affected. Adding an accessor is additive and requires a minor `MODULE_CONTRACT_VERSION` and WIT package-version bump. It adds no REST endpoint, MCP tool/resource, dependency, table, migration, or user-data format. It follows the existing CloudEvents 1.0 event-delivery model; no separate standard defines the in-process authorization capability. Photos adoption is a dependent change after this SDK contract is stable.

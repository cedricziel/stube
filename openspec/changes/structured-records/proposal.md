# Store typed household records through the SDK

## Why

A family cannot track its inventory without a developer first designing storage for it. Tables needs to accept new fields at runtime. An independently installed module will need the same ability without gaining database credentials. Centralizing tenant isolation and schema validation closes that shared access risk.

## What Changes

Add an optional Records service to the core and public SDK. Prove a module can define an inventory, record two appliances, rename a field, query the original values and export them. A second module and a different household cannot inspect them. Stop at this SDK boundary. [Tables](../household-tables/proposal.md) delivers the household experience.

## Capabilities

### New Capabilities

- `record-collections` — ownership and grants within one household.
- `record-schemas` — stable typed columns.
- `record-storage` — conditional writes, changes and events.
- `record-queries` — bounded reads.
- `record-portability` — readable exports.

### Modified Capabilities

None.

## Impact

Additive ModuleCtx capability, Rust and WIT contract, PostgreSQL schema, authorization, changes and transactional CloudEvents 1.0. No user endpoints, MCP tools or client changes here. No SQL interface, guest runtime, workflow engine or conversion of existing module storage.

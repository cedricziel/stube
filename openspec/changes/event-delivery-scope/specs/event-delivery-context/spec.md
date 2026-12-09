# Spec Delta

## Purpose

Provides household event handlers with the trusted, host-minted scope of their delivery transaction so they can perform module-owned authorization work without constructing system authority themselves.

## ADDED Requirements

### Requirement: Household delivery carries its host-minted scope
The system SHALL make the exact host-minted household scope used to open a household event delivery transaction available through that delivery's trusted context. A module SHALL NOT be able to construct an event scope, and an event scope SHALL remain opaque at the module boundary.

#### Scenario: Handler uses its delivery scope for owned authorization
- **WHEN** an enabled household module handles an event and writes tuples for its own object type using the scope from that delivery
- **THEN** the host accepts the scoped authorization operation in the event transaction and commits it atomically with the delivery cursor

#### Scenario: Scope cannot authorize another household
- **WHEN** a module attempts to use a scope from household A with household B's transaction for a scoped authorization write
- **THEN** the authorization operation is refused and household B's authorization data is unchanged

#### Scenario: Module cannot mint an event scope
- **WHEN** a module is built against the public SDK without host-only features
- **THEN** it cannot construct an event scope from a household identifier or event payload

### Requirement: Instance delivery has no household scope
The system SHALL expose no household transaction scope through an instance-scope delivery.

#### Scenario: Core instance subscriber receives an instance delivery
- **WHEN** a core instance-scope subscriber handles an event
- **THEN** the delivery context has no household scope to pass to household-scoped module operations

# Preserve typed fields across renames

## Purpose

Records will identify fields independently of labels and validate text, decimal, Boolean and date values without implicit conversion.

## ADDED Requirements

### Requirement: Preserve typed fields across renames

Records SHALL identify fields independently of labels and validate text, decimal, Boolean and date values without implicit conversion.

#### Scenario: Rename a populated column
- **WHEN** an owner renames Price to Cost and adds an optional date column
- **THEN** the price retains its ID, values and queries and existing rows have a blank date

#### Scenario: Protect existing values
- **WHEN** an owner attempts a type change or duplicate name
- **THEN** 400 urn:stube:problem:validation leaves schema and values intact

#### Scenario: Denied access
- **WHEN** an editor alters a schema or a user with read access tries to alter a module-managed schema outside provisioning
- **THEN** the operation fails with 403 urn:stube:problem:forbidden and releases no protected data or changes

#### Scenario: Retry each mutation
- **WHEN** an authorized caller repeats any successful mutation with the same inputs and Idempotency-Key
- **THEN** the original result is returned without duplicate objects, revision increments or grant changes

# Household Workflows

## Purpose

Let a household member automate one pantry purchase and understand whether the shopping item was added.

## ADDED Requirements

### Requirement: Configure a rule from any client

Workflows SHALL provide owner-only creation, listing, inspection, editing and disabling through equivalent REST, MCP, web and Hub operations. Enabling or editing requires explicit approval of the source, condition and shared effect.

#### Scenario: Confirm the shopping action
- **WHEN** a member opens Workflows from either launcher and selects a Tables row, stock and minimum decimal fields, a household shopping list and a label
- **THEN** the guided editor previews the condition, destination audience and label before confirmation and stays in the app
- **AND** REST and MCP can create and read the same definition with the same grants, and renaming a field preserves the binding

#### Scenario: Deny an unauthorized binding
- **WHEN** any client names a hidden row, list, another owner's rule or a different household
- **THEN** discovery omits it and direct access matches a missing object (404 urn:stube:problem:not-found), including cached retries
- **AND** missing operation scope yields 403 urn:stube:problem:forbidden and no tool discovery, data or side effects

#### Scenario: Retry a mutation
- **WHEN** an authorized client repeats create, edit, disable or retry with the same Idempotency-Key and input
- **THEN** REST and MCP return the same outcome with one effect and both visual clients reflect it once
- **AND** a stale competing edit fails with 409 urn:stube:problem:conflict

### Requirement: Act once per committed crossing

The system SHALL add one unchecked item through the authorized Tasks action for each eligible update from stock at or above minimum to stock below minimum, evaluating both fields at each revision.

#### Scenario: Rapid updates and retries
- **WHEN** minimum is 3 and stock moves from 3 to 2 to 1 to 3 to 2 before delayed, reordered and repeated delivery
- **THEN** the two downward crossings yield exactly two items even after a worker crash following item commit
- **AND** creation below minimum, activation while low, missing operands, unrelated edits while low and rolled-back changes yield none

#### Scenario: Stop unauthorized or recursive effects
- **WHEN** source access, membership or destination authority is revoked before execution, the rule changes or is disabled, an attempt falls in a suspension of the household, or delivery crosses households or exceeds one automation hop
- **THEN** no item is written and no retry can bypass the stop
- **AND** public events, job payloads, logs and errors reveal no private cell or shopping label

### Requirement: Inspect and recover a run

Workflows SHALL show equivalent paged history, run detail and safe retry eligibility on all four surfaces.

#### Scenario: Recover from a transient failure
- **WHEN** the owner inspects a failed run in Hub or web and retries from any surface
- **THEN** the safe reason, time and updated outcome agree through REST and MCP, and concurrent retries create at most one item
- **AND** retrying a successful or permanently stopped run with a fresh key fails with 409 urn:stube:problem:conflict

#### Scenario: Restrict history and retry
- **WHEN** a different member or household requests history, detail or retry on any surface
- **THEN** results omit hidden runs and direct requests fail with 404 urn:stube:problem:not-found without effects
- **AND** an owner who lost source access sees only a generic stopped state and can disable, while retry fails with 403 urn:stube:problem:forbidden

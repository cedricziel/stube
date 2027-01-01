# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: Load from the operator's folder`
- TO: `### Requirement: Load from the folder and from approved versions`

## MODIFIED Requirements

### Requirement: Load from the folder and from approved versions

The server SHALL load components only at startup, and only from the folder that its configuration names and from the versions that an instance administrator approved. A package in the folder SHALL win over an approved version with the same ID.

#### Scenario: No folder
- **WHEN** no folder is configured and no version is approved
- **THEN** the server starts as before and compiles no component

#### Scenario: Valid package
- **WHEN** the folder holds a package with a manifest and a component
- **THEN** the module is listed with its version and stays off until a household manager turns it on

#### Scenario: Unusable package
- **WHEN** a package is malformed, too large, built for an incompatible contract, or uses the ID of another module
- **THEN** the server logs the package and the reason, leaves it out, and starts every other module

#### Scenario: Unsupported import
- **WHEN** a component imports anything that the `wasm-module` world does not offer, such as network, files or environment
- **THEN** the server leaves the package out and logs the name of the import

#### Scenario: Removed package
- **WHEN** the operator removes a package and restarts
- **THEN** its routes and tools are gone and its records remain, and they are available again when the package returns

#### Scenario: Same ID in both places
- **WHEN** the folder holds a package with the ID of an approved version
- **THEN** the one in the folder runs, and the page says why the approved version does not

## ADDED Requirements

### Requirement: Deletions always ask

An assistant SHALL ask the member before every call of an action that a component declares as destructive. No standing approval SHALL replace that question.

#### Scenario: Member allowed unasked changes
- **WHEN** a member allowed an assistant to make changes in a module from outside without asking, and the assistant calls a destructive action
- **THEN** the assistant asks first, and a decline changes nothing

#### Scenario: Other changes
- **WHEN** the same assistant calls an action that changes but does not delete
- **THEN** it runs without a question, as before

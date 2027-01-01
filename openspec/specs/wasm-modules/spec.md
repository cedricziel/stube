# wasm-modules Specification

## Purpose

Let an operator run a module that was built outside the Stube repository, without giving it more access than the member who calls it.

## Requirements

### Requirement: Published contract

Stube SHALL publish WIT files that resolve as one package and define a `wasm-module` world.

#### Scenario: Build outside the repository
- **WHEN** a developer builds the example with only the published WIT files and public crates
- **THEN** the result is a component that the server accepts

#### Scenario: Older component on a newer server
- **WHEN** a component built for an earlier minor version from 1.63 on of the same major contract is loaded
- **THEN** it runs without being rebuilt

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

### Requirement: Act as the calling member

A component SHALL reach only its own collections, as the member who made the call and in that member's household.

#### Scenario: Add and find an item
- **WHEN** a member adds an item through REST and searches for it through MCP
- **THEN** both return the same item

#### Scenario: Member without a grant
- **WHEN** another member of the household, without a grant, asks for the collection by its ID
- **THEN** both transports return 404 `urn:stube:problem:not-found`, as for an unknown ID

#### Scenario: Another household
- **WHEN** a member of another household uses the same ID
- **THEN** both transports return 404 `urn:stube:problem:not-found`

#### Scenario: Another module's collection
- **WHEN** a component opens a collection that belongs to another module
- **THEN** it receives not-found, even when the member can read that collection

#### Scenario: Module turned off
- **WHEN** a household has not turned the module on
- **THEN** REST returns 404 `urn:stube:problem:not-found` and MCP does not list its tools

#### Scenario: Missing token scope
- **WHEN** a token lacks the scope that an action needs
- **THEN** REST returns 403 `urn:stube:problem:forbidden` and MCP does not list the tool

#### Scenario: Retried change
- **WHEN** a client repeats a completed change with the same `Idempotency-Key`
- **THEN** it receives the first response and the component does not run again

#### Scenario: Retried change after access ended
- **WHEN** a member repeats a completed change with the same `Idempotency-Key` after losing the grant, or after their role was lowered
- **THEN** both transports return 404 `urn:stube:problem:not-found` without the first response, and the component does not run

#### Scenario: Repeated read after access ended
- **WHEN** a member repeats a read-only action with the same `Idempotency-Key` after losing the grant
- **THEN** the action runs against current grants and returns 404 `urn:stube:problem:not-found`

### Requirement: Hold a component to its declaration

The host SHALL enforce what an action declares about itself.

#### Scenario: Read-only action writes
- **WHEN** an action declared read-only tries to change a record
- **THEN** the host refuses the change and nothing is written

#### Scenario: Undeclared deletion
- **WHEN** an action that is not declared destructive tries to delete a record or remove a grant
- **THEN** the host refuses the change and nothing is removed

#### Scenario: Refusal after a change

- **WHEN** an action changes a record and then answers with a problem
- **THEN** the caller gets a server error, and an assistant cannot use the member's confirmation again

#### Scenario: Invalid input
- **WHEN** the input does not match the schema that the action declares
- **THEN** both transports return 400 `urn:stube:problem:validation` without running the component

#### Scenario: Output for an assistant
- **WHEN** a component returns text to an MCP client
- **THEN** the host marks the output as user-controlled, whatever the component declares

### Requirement: Contain a failing component

A failing component SHALL end only its own call.

#### Scenario: Endless loop
- **WHEN** an action does not finish within the time limit
- **THEN** the call ends with a problem response, and requests to other modules succeed while it runs

#### Scenario: Too much memory
- **WHEN** an action asks for more memory than the limit
- **THEN** the call ends with a problem response and the server's own memory stays within the configured bound

#### Scenario: Trap
- **WHEN** an action traps
- **THEN** the caller receives 500 `urn:stube:problem:internal` without details from the component, and the next call runs in a fresh instance

#### Scenario: Too many calls
- **WHEN** more calls arrive than the module may run at once
- **THEN** the extra calls wait within the same time limit and other modules are not delayed

### Requirement: Deletions always ask

An assistant SHALL ask the member before every call of an action that a component declares as destructive. No standing approval SHALL replace that question.

#### Scenario: Member allowed unasked changes
- **WHEN** a member allowed an assistant to make changes in a module from outside without asking, and the assistant calls a destructive action
- **THEN** the assistant asks first, and a decline changes nothing

#### Scenario: Other changes
- **WHEN** the same assistant calls an action that changes but does not delete
- **THEN** it runs without a question, as before

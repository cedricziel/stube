# Spec Delta

## Purpose

A person says yes before an assistant does something that reaches other people, whatever they
allowed it to do without asking.

## ADDED Requirements

### Requirement: Calls that always ask

A module SHALL be able to require the person's yes for one call of a tool that it marked for
this. The host SHALL ask the module before it decides whether the tool may run without a
question, and no standing choice SHALL exempt such a call.

#### Scenario: Standing choice switched on

- **WHEN** the person ticked "Let it delete or overwrite without asking me" and the module requires a yes for a call
- **THEN** the server asks, and nothing runs until the person agrees

#### Scenario: A tool that does not ask otherwise

- **WHEN** the tool only adds data and the module requires a yes for a call
- **THEN** the server asks for this call, and other calls of the tool run at once

#### Scenario: The app cannot ask

- **WHEN** the module requires a yes and the app cannot show a question, or the call comes on a path where nobody can be asked
- **THEN** the call is refused with `urn:stube:problem:mcp:confirmation-required` and nothing runs

#### Scenario: Repeated call

- **WHEN** an app repeats a call whose result is stored, with the same idempotency key
- **THEN** it gets the stored result without another question, if the approval still covers the tool

#### Scenario: Approval without the tool

- **WHEN** the module requires a yes for a call of a tool that the stored approval does not list, or whose scopes it lacks
- **THEN** the call returns JSON-RPC error `-32602`, and no question is asked

#### Scenario: Shared after the question

- **WHEN** a person was asked about a call that reached nobody else, the calendar is then shared, and the person says yes to the older question
- **THEN** nothing runs on that yes: the server asks again, or refuses with `urn:stube:problem:conflict` where the call waited for its answer

#### Scenario: Other modules

- **WHEN** a module does not say anything about its calls
- **THEN** its tools ask and run as they did before

### Requirement: The consent names calls that always ask

The consent SHALL say for each such tool when Stube always asks, and SHALL NOT say without
exception that the tool makes changes without asking.

#### Scenario: Consent for Calendar

- **WHEN** a member reaches the consent for an app that can add events
- **THEN** the page says that Stube always asks when it sets a reminder that rings for other people

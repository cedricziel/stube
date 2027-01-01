# Spec Delta

## Purpose

Gives every module household-wide and per-account settings with a declared schema and defaults, stored and served by the core, so modules and apps need no settings code of their own.

## ADDED Requirements

### Requirement: Modules declare their settings with JSON Schema

A module SHALL be able to contribute a JSON Schema 2020-12 document for household settings and one for account settings, each with defaults. A schema that does not compile or whose defaults do not validate SHALL abort startup.

#### Scenario: Invalid default

- **WHEN** `calendar` declares `week_start` as an enum of weekday names with default `"Funday"`
- **THEN** startup fails naming `calendar` and `week_start`

### Requirement: Effective settings combine stored values and defaults

`GET /api/v1/settings/{module}` SHALL return `{"household": {...}, "account": {...}}` for the caller's household and account, filling every key without a stored value from the schema default. A stored value that no longer validates SHALL be replaced by the default and logged. MCP `core_get_settings` SHALL return the same object to an assistant that also holds the module's read scope.

#### Scenario: Defaults only

- **WHEN** a member reads `calendar` settings and nothing is stored
- **THEN** the response is `200` with every schema default

#### Scenario: REST and MCP agree

- **WHEN** the same member reads `calendar` settings over REST and with `core_get_settings`
- **THEN** both return the same object

#### Scenario: Module off for the household

- **WHEN** a member reads `notes` settings while `notes` is off for the household
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Share-link principal denied

- **WHEN** a share-link principal reads `calendar` settings
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden`

### Requirement: Settings change by validated merge patch

`PATCH /api/v1/settings/{module}/household` and `PATCH /api/v1/settings/{module}/account` SHALL apply a JSON Merge Patch (RFC 7396), validate the result against the schema and store it. Household settings require permission to manage the household; account settings change only the caller's own. Both SHALL accept an `Idempotency-Key`. MCP `core_update_settings` SHALL behave the same.

#### Scenario: Member changes own account setting

- **WHEN** a member patches `calendar` account settings with `{"default_view": "week"}`
- **THEN** the response is `200` with the new effective account settings

#### Scenario: Member denied household settings

- **WHEN** a `member` patches `calendar` household settings
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and nothing changes

#### Scenario: Invalid value

- **WHEN** an admin patches `calendar` household settings with `{"week_start": "Funday"}`
- **THEN** the response is `400` with problem type `urn:stube:problem:validation` and an error with pointer `/week_start`

#### Scenario: Retried with the same key

- **WHEN** the member retries the account patch with the same `Idempotency-Key` and body
- **THEN** the response repeats the first one

#### Scenario: Same change over MCP

- **WHEN** the member sends the same patch with `core_update_settings`
- **THEN** the stored settings and the returned object equal those of the REST call

### Requirement: An assistant changes settings only with access and agreement

Besides `core:write`, `core_update_settings` SHALL need the module's own write scope, in the token and in the stored approval. It SHALL run only after the person agreed to that change, whatever they allowed the assistant to do without asking. It SHALL refuse a change that does not fit in the question whole, and keys that the module does not declare.

#### Scenario: The person is asked first

- **WHEN** an assistant of an admin calls `core_update_settings` for the household
- **THEN** the question names the module, each changed setting with its new value and that it is for everyone in the household
- **AND** nothing changes unless the person agrees

#### Scenario: A change that hides in a long question

- **WHEN** an assistant sends `face_recognition` together with a made-up key of 200 characters
- **THEN** the result is the problem `urn:stube:problem:validation` and nothing changes, also after the person agreed

#### Scenario: Assistant without access to the module

- **WHEN** an assistant with `core:write` but not `calendar:write` calls `core_update_settings` for `calendar`
- **THEN** the result is the problem `urn:stube:problem:forbidden` and nothing changes

### Requirement: Settings of a module that is off cannot be written

When `{module}` is off for the household, both PATCH endpoints and MCP `core_update_settings` SHALL return `404` with problem type `urn:stube:problem:not-found` and store nothing.

#### Scenario: Patch for a module that is off

- **WHEN** a member patches `calendar` account settings while `calendar` is off for the household
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found` and no setting changes

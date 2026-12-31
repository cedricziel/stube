# Spec Delta

## Purpose

Lets each household choose which installed modules it uses, tells clients how to integrate the modules a household has on, and lets an owner remove a module's data.

## ADDED Requirements

### Requirement: Module enablement is decided per household

A module installed and enabled on the instance SHALL be on for a household when the household has turned it on, or when the household has made no choice and the module's manifest marks it `default_enabled`. The core SHALL expose this decision to every enforcement point. A change of the household's choice SHALL take effect for every enforcement point of the writing process at once, and for every other process within 5 seconds.

#### Scenario: Default

- **WHEN** `notes` is `default_enabled` and household A has never changed it
- **THEN** `notes` is on for A

#### Scenario: Household turned it off

- **WHEN** household A turned `notes` off
- **THEN** `notes` is off for A and still on for household B

#### Scenario: Instance-disabled module

- **WHEN** `notes` is disabled in the instance configuration
- **THEN** it is off for every household, whatever the households chose

### Requirement: Members can list the household's modules

`GET /api/v1/household/modules` SHALL list installed modules with `id`, `version`, `enabled`, `protocols`, `name` (the label of the navigation entry, for a module that has one, whether it is on or off), `names` (that label in other languages, by language tag, when it has any) and, for enabled modules, their client surface. Principals that may manage the household SHALL also see disabled modules; other members SHALL see only enabled ones. MCP `core_list_modules` SHALL return the same list.

#### Scenario: Member lists modules

- **WHEN** a `member` of household A lists modules while `files` is on and `notes` is off
- **THEN** the response is `200` with `files` only

#### Scenario: Admin lists modules

- **WHEN** an `admin` of household A lists modules
- **THEN** the response contains `files` with `enabled: true` and its surface, and `notes` with `enabled: false`, its name, its German name and no surface

#### Scenario: REST and MCP agree

- **WHEN** the same member lists modules over REST and calls `core_list_modules` over MCP
- **THEN** both return the same items

#### Scenario: Share-link principal denied

- **WHEN** a share-link principal requests the list
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden`

### Requirement: Client surfaces let apps integrate unknown modules

Each module MAY contribute a client surface: a navigation entry (name and icon from the shared icon set), deep-link route patterns, "open with" handlers by MIME type and share targets. The module list SHALL publish it unchanged for enabled modules.

#### Scenario: Open with

- **WHEN** `music` declares an "open with" handler for `audio/flac` at route `/music/play/{id}`
- **THEN** the module list entry for `music` contains that handler, so an app compiled without `music` can offer it for FLAC files

### Requirement: Household admins turn modules on and off

`PUT /api/v1/household/modules/{id}` with `{"enabled": bool}` SHALL record the household's choice. It requires permission to manage the household and SHALL accept an `Idempotency-Key`.

#### Scenario: Admin turns a module off

- **WHEN** an `admin` of household A sends `{"enabled": false}` for `notes`
- **THEN** the response is `200` with `enabled: false`, `notes` is off for A, and one `dev.stube.core.module.disabled` event with `data.module` = `notes` is emitted for A

#### Scenario: Setting the current value again

- **WHEN** the admin sends `{"enabled": false}` for `notes` while it is already off for A
- **THEN** the response is `200` and no event is emitted

#### Scenario: Member denied

- **WHEN** a `member` of household A sends the same request
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and nothing changes

#### Scenario: Unknown module

- **WHEN** an admin sends the request for module `nonexistent`
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Retried with the same key

- **WHEN** the admin retries the request with the same `Idempotency-Key` and body
- **THEN** the response repeats the first one and the choice is recorded once

### Requirement: Owners purge a module's household data

`DELETE /api/v1/household/modules/{id}/data` SHALL require the `core:admin` scope and, for an owner and a module that is off for the household, start a purge that runs the module's purge hook for that household, deletes that household's Records collections of the module and its `core.settings` rows (household and account scoped) in the same job transaction, and then emits `dev.stube.core.module.purged`. It SHALL answer `202` with the purge job and accept an `Idempotency-Key`.

#### Scenario: Owner purges a disabled module

- **WHEN** the owner of household A purges `notes`, which is off for A
- **THEN** the response is `202` with a job reference, `m_notes` and `core.settings` hold no rows of `notes` for A once the job completes, and one `dev.stube.core.module.purged` event with `data.module` = `notes` is emitted for A

#### Scenario: Module still on

- **WHEN** the owner purges `notes` while it is on for A
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict` and nothing is deleted

#### Scenario: Owner token without core:admin

- **WHEN** the owner sends the purge request with a token that lacks `core:admin`
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and nothing is deleted

#### Scenario: Admin denied

- **WHEN** an `admin` who is not an owner sends the purge request
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and nothing is deleted

#### Scenario: Retried with the same key

- **WHEN** the owner retries the purge with the same `Idempotency-Key`
- **THEN** the response is the same `202` with the same job reference and no second purge starts

#### Scenario: Retrying a failed purge job

- **WHEN** an `admin` of household A or an instance admin retries a dead or cancelled `core.module-purge` job
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict` and the job does not run; the owner purges again

#### Scenario: Purge hook of an instance-disabled module

- **WHEN** the owner purges a module that the instance disables and that contributes a purge hook
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict` and nothing is deleted

#### Scenario: Rows survive the default purge

- **WHEN** a module's delete triggers write rows of the household again faster than the default purge removes them
- **THEN** the purge fails, deletes nothing and emits no `dev.stube.core.module.purged`

### Requirement: A purge requires the household to have turned the module off

For a purge, a module SHALL count as off only when the household's choice is off: its stored choice, else the manifest default. The instance setting SHALL NOT count, neither at the request nor in the job.

#### Scenario: Module off only because the instance disables it

- **WHEN** the owner of household A, which made no choice for `notes` (on by default), purges `notes` while the instance disables it
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict`, its detail says to turn the module off for this household first, and nothing is deleted
- **AND** after `PUT {"enabled": false}` the purge is accepted with `202`

### Requirement: A purge stops the module's jobs first

The purge SHALL remove the module's jobs and schedules in the household before deleting data, and SHALL delete no data while a job of the module runs there.

#### Scenario: A job of the module is running

- **WHEN** the owner purges `notes` while a `notes` job runs for A
- **THEN** the job is asked to stop, and `notes` data of A is deleted only after it has stopped

### Requirement: A module write does not outlive the module being turned off

A request's transaction that writes a module's rows SHALL commit only if the household has not turned the module off by then. It SHALL otherwise fail like a request for a disabled module (`404`), write nothing to the database, and not be replayed for its `Idempotency-Key`.

#### Scenario: Write admitted before the disable

- **WHEN** a member's write to `notes` of household A is admitted, the admin turns `notes` off and the owner purges it, and the write then commits
- **THEN** the write fails with `404`, `m_notes` holds no row of it, and turning `notes` on again shows none

#### Scenario: Another instance with an old view

- **WHEN** `notes` is turned off through one server instance and, within 5 s, a write reaches another instance that still takes it for on
- **THEN** the response is `404` and nothing is written

#### Scenario: Same key after turning the module on again

- **WHEN** a write refused this way is retried with the same `Idempotency-Key` after `notes` is on again
- **THEN** it runs and succeeds

#### Scenario: Write that commits first

- **WHEN** a write already passed the check when the purge starts
- **THEN** the purge waits for its commit and deletes its rows

#### Scenario: Another household

- **WHEN** household A turns `notes` off while household B writes to `notes`
- **THEN** the write of B succeeds

#### Scenario: A change of the choice that does not finish

- **WHEN** a write cannot tell within 2.5 s whether a waiting change of the choice turns the module off
- **THEN** it fails with `503` `urn:stube:problem:not-ready` and writes nothing

### Requirement: A pending purge never deletes data created after re-enabling

While a purge of a module is queued or running for a household, the server SHALL refuse to turn that module on for the household. The purge job SHALL re-check, under the same lock that enabling takes, that the household's choice is still off; if it is on, the job SHALL delete nothing and emit no `dev.stube.core.module.purged` event.

#### Scenario: Turning the module on while a purge is pending

- **WHEN** an `admin` of household A sends `{"enabled": true}` for `notes` while a purge of `notes` for A is queued or running
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict`, `notes` stays off for A, and the purge proceeds

#### Scenario: Module turned on for the household before the job runs

- **WHEN** a purge of `notes` for household A was accepted, the household's choice for `notes` is on again when the job runs, and the instance disables `notes` in the process that runs it
- **THEN** the job finishes without deleting any row of `m_notes`, emits no `dev.stube.core.module.purged` event, and the notes remain

#### Scenario: Turning the module on after the purge finished

- **WHEN** the purge of `notes` for A has finished and the admin sends `{"enabled": true}`
- **THEN** the response is `200` with `enabled: true` and `m_notes` holds no rows of A from before the purge

#### Scenario: Purging or turning off again while a purge runs

- **WHEN** the owner sends the purge request again, or `{"enabled": false}`, while a purge of `notes` for A is running
- **THEN** the server answers without waiting for it: the purge request with `202` and the running purge's job, the `PUT` with `200` and `enabled: false` when the household's choice is already stored as off

#### Scenario: Purging again while the purge is being cancelled

- **WHEN** an admin cancelled the running purge of `notes` for A and the owner sends the purge request before it stopped
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict` without waiting, and turning `notes` on is still refused

#### Scenario: Turning off stores the choice while a purge is pending

- **WHEN** an admin of A, which made no choice for a module that is off by default, sends `{"enabled": false}` while its purge is pending
- **THEN** the choice is stored as off, so a later default of on does not turn the module on

#### Scenario: Purging again after the hook went out of reach

- **WHEN** the instance disables a module with a purge hook after its purge was accepted and the owner sends the purge request again
- **THEN** the response is `409` with problem type `urn:stube:problem:conflict`

#### Scenario: Member denied while a purge is pending

- **WHEN** a `member` of household A sends `{"enabled": true}` for `notes` while its purge is pending
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and nothing changes

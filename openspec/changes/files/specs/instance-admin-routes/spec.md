# Spec Delta: instance-admin-routes

## Purpose

Lets a module offer instance administration (such as which households may use an external mount) to instance admins, whose tokens belong to no household, and keep that instance-wide choice outside the configuration file.

## ADDED Requirements

### Requirement: Module routes for instance admins

A module SHALL be able to contribute REST routes marked `instance_admin`, which the gateway SHALL mount under `/api/v1/admin/<module>/`, SHALL serve only to principals with scope `instance:admin` (with step-up for unsafe methods), SHALL serve without household binding, and SHALL document in OpenAPI. The gateway SHALL ignore `Idempotency-Key` on these routes, and startup SHALL fail when such a route is not a `GET`, `PUT` or `DELETE`.

#### Scenario: Instance admin reaches a module admin route

- **WHEN** an instance admin calls `GET /api/v1/admin/files/mounts` with an `instance:admin` token bound to no household
- **THEN** the Files handler runs and the response is 200

#### Scenario: Household token on an admin route

- **WHEN** a household owner without `instance:admin` calls the same route
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Missing step-up

- **WHEN** an instance admin whose last authentication is older than the step-up window sends a `PUT` to a module admin route
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: POST route refused at startup

- **WHEN** a module contributes an `instance_admin` route with method `POST`
- **THEN** startup fails naming the module and the path

### Requirement: Module instance settings

The core SHALL store one JSON document of instance settings per module, validated against the module's `InstanceSettingsSchema` contribution; a module SHALL read only its own document, from any scope, and SHALL write it only on behalf of a principal with `instance:admin`. Writes SHALL be visible to every process within five seconds.

#### Scenario: Module reads its settings in a household job

- **WHEN** a Files job in household H reads its instance settings after an instance admin changed them
- **THEN** it sees the new document within five seconds

#### Scenario: Write without instance admin

- **WHEN** a Files handler tries to write instance settings for a household principal
- **THEN** the write fails with problem type `urn:stube:problem:forbidden` and the document is unchanged

#### Scenario: Invalid document

- **WHEN** an instance admin's write does not match the module's schema
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to the invalid member

#### Scenario: Repeated write

- **WHEN** the same full document is written twice
- **THEN** the stored document equals the one after the first write

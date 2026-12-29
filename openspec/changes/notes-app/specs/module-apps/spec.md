# Spec Delta: module-apps

## ADDED Requirements

### Requirement: A module offers further apps

A module SHALL be able to declare apps beside its own navigation entry, each with an id, a name, an icon and deep-link routes. The web desktop and Hub SHALL show each app like a module of its own. An app SHALL be available exactly when its module is on and the caller may read that module.

#### Scenario: An app of its own

- **WHEN** a module that is on for the household declares the app `notes`
- **THEN** the UI manifest lists `notes` with the module's bundle, and `/app/notes` opens a window of that app

#### Scenario: The module is turned off

- **WHEN** the household turns the module off
- **THEN** the app is in neither the UI manifest nor `GET /api/v1/household/modules`

#### Scenario: Denied

- **WHEN** a session lacks the module's read scope
- **THEN** the app is listed with `authorized: false`, exactly like the module

#### Scenario: A declaration that cannot work

- **WHEN** an app uses an id that a module or another app has, an unknown icon or a route outside its own id
- **THEN** the server refuses to start and names the module and the app

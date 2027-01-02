## ADDED Requirements

### Requirement: The address of a task or an appointment opens in Hub

"Open a link" and a Hub link SHALL accept the address of a list in Tasks, alone or with `?task=` and the UUID of a task, and the address of an appointment in Calendar, alone or with `?day=` and a date. Every other query SHALL be refused, also a second parameter, an ID of another form and a date that the calendar does not have. Hub SHALL hand the query to the app unchanged, and the app SHALL check access.

#### Scenario: Pasted address of a task

- **WHEN** a person pastes the address of a list with `?task=` into "Open a link" and chooses Open
- **THEN** Hub SHALL close Settings, select Tasks and hand it the list and the task

#### Scenario: Pasted address of an appointment

- **WHEN** a person pastes the address of an appointment with `?day=` and chooses Open
- **THEN** Hub SHALL close Settings, select Calendar and show the appointment on that day

#### Scenario: Any other query

- **WHEN** the address has another parameter, a second one, or a day such as `2026-02-30`
- **THEN** Hub SHALL open nothing, send nothing and stay on the screen

## MODIFIED Requirements

### Requirement: A Hub link opens any page an app declares

Hub SHALL open the web address in a `dev.stube.general:/open?url=…` link when it is on the signed-in server, has no fragment, no user information and no query other than that of a task or an appointment, and names a route that an enabled app with a tab in Hub declares and that is not a share target. Hub SHALL decide this from the app list, SHALL never fetch the address, and SHALL leave access to the app that shows the page. Files folders and files SHALL keep their manifest and lookup checks.

#### Scenario: Page of a hosted app

- **WHEN** Hub receives the address of a note that Notes declares a route for
- **THEN** Hub SHALL close Settings screens above the tabs, select Notes and show that note

#### Scenario: Page of a native app

- **WHEN** Hub receives the address of a list in Tasks
- **THEN** Hub SHALL select Tasks and show that list

#### Scenario: Object the person cannot see

- **WHEN** the address names an object that the server answers with 404 `urn:stube:problem:not-found` for this account
- **THEN** the app SHALL say it cannot show it and reveal nothing about it

#### Scenario: Address that is not a page

- **WHEN** the address is on another server, has any other query, names an undeclared route, a share target or an app that is off
- **THEN** Hub SHALL open nothing, send nothing and say so without repeating the address

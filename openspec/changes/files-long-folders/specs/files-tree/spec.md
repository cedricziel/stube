# Spec Delta: files-long-folders (tree)

## ADDED Requirements

### Requirement: Find a child by its name

`GET /api/files/v1/folders/{id}/children` and `files_list` SHALL take an optional `name` and then return only the child whose name equals it as names are compared for uniqueness, if the caller can view it.

#### Scenario: Another case

- **WHEN** a folder contains `Paperwork` and `Paperwork 2.pdf` and a member lists it with `name=PAPERWORK`
- **THEN** the page holds only `Paperwork`

### Requirement: Names in the order people count

The folder listing SHALL order names without regard to case, with numbers by their value, on every page and in both directions, and SHALL place changed children in the same order.

#### Scenario: Scans

- **WHEN** a folder contains `Scan 2`, `scan 10` and `Scan 100` and a member lists it by name
- **THEN** they come in this order

### Requirement: Place changed children

`GET /api/files/v1/folders/{id}/children/placed` SHALL take 1 to 100 child IDs, `sort` and `order`, and return the children of the folder among them that the caller can view, in list order, each with the ID of the child before it as `previous`, or null for the first. When the caller cannot view the child before it, the answer SHALL leave `previous` out. It SHALL leave out every other ID without saying why. A view link SHALL be refused.

#### Scenario: A new file in the middle

- **WHEN** a folder lists `a`, `b`, `c` and a member asks to place `b`
- **THEN** the answer holds `b` with the ID of `a` as `previous`

#### Scenario: Behind a hidden file

- **WHEN** a member asks to place a file and cannot view the child before it
- **THEN** the answer holds the file without `previous`

#### Scenario: Denied

- **WHEN** a member asks to place a file of another member's home and an ID that does not exist
- **THEN** the answer is 200 and holds neither

#### Scenario: Folder without view

- **WHEN** a member asks to place children of a folder they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: View link

- **WHEN** a guest with a view link asks to place children of the shared folder, of another folder or of one that does not exist
- **THEN** every response is the same 403 with problem type `urn:stube:problem:forbidden`
